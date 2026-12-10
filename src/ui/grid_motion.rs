//! Moves between grid cells and grids, shown: the screen slides to the cell moved
//! to, or fades to another grid, and a small map of the grid shows where the
//! current cell went. The slide plays on an overlay over the display while rift
//! moves the windows under it: the cell left is a capture of the display taken
//! before they move, the cell arrived at is the wallpaper with a capture of each
//! of its windows where the layout puts them.

use std::fmt;
use std::time::{Duration, Instant, SystemTime};

use block2::RcBlock;
use cgs::compositor::{
    CgsWindow, CgsWindowError, WindowSurface, release_layer_tree, with_disabled_actions,
};
use objc2::AnyThread;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_app_kit::{NSColor, NSFont, NSPopUpMenuWindowLevel};
use objc2_core_foundation::{CFRetained, CFString, CFType, CGPoint, CGRect, CGSize};
use objc2_core_graphics::{CGColor, CGImage};
use objc2_foundation::{NSArray, NSError, NSNumber, NSObjectNSKeyValueCoding, NSString, NSValue};
use objc2_quartz_core::{
    CABasicAnimation, CACurrentMediaTime, CAFrameRateRange, CAKeyframeAnimation, CALayer,
    CAMediaTiming, CAMediaTimingFunction, CASpringAnimation, CATextLayer, CATransaction,
    kCAFillModeBackwards,
};
use objc2_screen_capture_kit::{
    SCContentFilter, SCDisplay, SCScreenshotManager, SCShareableContent, SCStreamConfiguration,
    SCWindow,
};

use crate::common::collections::HashMap;
use crate::ui::wallpaper;

pub mod edge;

pub type Image = CFRetained<CGImage>;

/// Carries ScreenCaptureKit's results from its queue to the reactor.
pub struct SendBox<T>(pub T);
unsafe impl<T> Send for SendBox<T> {}

impl<T> fmt::Debug for SendBox<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { f.write_str("SendBox") }
}

/// What the captures and timers report back to the reactor.
#[derive(Debug)]
pub enum Note {
    /// The list, and which displays it was asked for of.
    Content(u64, SendBox<Option<Retained<SCShareableContent>>>),
    Wallpaper {
        display: u32,
        rect: CGRect,
        image: Option<SendBox<Image>>,
        /// Which displays it is of, and when it was asked for.
        asked: (u64, SystemTime),
    },
    Window {
        generation: u64,
        window: u32,
        image: Option<SendBox<Image>>,
    },
    /// Start the slide with whatever captures have arrived.
    Start(u64),
    /// The slide is over: the windows are in place under it.
    End(u64),
    HudFade(u64),
    HudGone(u64),
    /// Put out, then drop, the lit edge of that generation.
    EdgeFade(u64),
    EdgeGone(u64),
    /// Capture the carried windows again now that they have their new size.
    Recapture(u64),
    /// A carried window as it is at its new size.
    Carried {
        generation: u64,
        window: u32,
        image: Option<SendBox<Image>>,
    },
}

/// The slide's settings, for the Overview, which draws back the same way.
static MOTION: std::sync::Mutex<Option<crate::common::config::GridMotionSettings>> =
    std::sync::Mutex::new(None);

/// Note the slide's settings, when they are new.
pub fn set_motion(settings: &crate::common::config::GridMotionSettings) {
    if let Ok(mut motion) = MOTION.lock()
        && motion.as_ref() != Some(settings)
    {
        *motion = Some(settings.clone());
    }
}

/// The slide's motion as last noted.
pub fn motion() -> Motion {
    let settings = MOTION.lock().ok().and_then(|motion| motion.clone()).unwrap_or_default();
    Motion::new(&settings)
}

/// The scale to capture windows at on a display of `backing` scale: one point
/// a pixel, or the display's own with `full_resolution`.
pub fn capture_scale(backing: f64) -> f64 {
    let full = MOTION
        .lock()
        .ok()
        .is_some_and(|m| m.as_ref().is_some_and(|m| m.full_resolution));
    if full { backing.max(1.0) } else { 1.0 }
}

static OVERVIEW_OPEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Note whether the Overview is open: it shows moves itself, and a slide would
/// cover it.
pub fn set_overview_open(open: bool) {
    OVERVIEW_OPEN.store(open, std::sync::atomic::Ordering::Relaxed);
}

pub fn overview_open() -> bool { OVERVIEW_OPEN.load(std::sync::atomic::Ordering::Relaxed) }

static GRID_NUMBERS_OPEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Note whether the Overview shows the numbers a grid can take, so that the
/// number keys pick one of them.
pub fn set_grid_numbers_open(open: bool) {
    GRID_NUMBERS_OPEN.store(open, std::sync::atomic::Ordering::Relaxed);
}

/// The number (1-9) the key `keycode` types, on the top row or the keypad,
/// while the Overview shows the numbers a grid can take.
pub fn grid_number_key(keycode: u16) -> Option<usize> {
    GRID_NUMBERS_OPEN
        .load(std::sync::atomic::Ordering::Relaxed)
        .then(|| number_key(keycode))?
}

/// The number (1-9) the key `keycode` types, on the top row or the keypad.
fn number_key(keycode: u16) -> Option<usize> {
    const TOP_ROW: [u16; 9] = [18, 19, 20, 21, 23, 22, 26, 28, 25];
    const KEYPAD: [u16; 9] = [83, 84, 85, 86, 87, 88, 89, 91, 92];
    TOP_ROW
        .iter()
        .position(|&key| key == keycode)
        .or_else(|| KEYPAD.iter().position(|&key| key == keycode))
        .map(|index| index + 1)
}

/// Whether Reduce motion is on in the Accessibility settings, asked of the
/// system at most once a second.
pub fn system_reduces_motion() -> bool {
    static ASKED: std::sync::Mutex<Option<(Instant, bool)>> = std::sync::Mutex::new(None);
    let Ok(mut asked) = ASKED.lock() else { return false };
    match *asked {
        Some((at, reduce)) if at.elapsed() < Duration::from_secs(1) => reduce,
        _ => {
            let workspace = objc2_app_kit::NSWorkspace::sharedWorkspace();
            let reduce: bool =
                unsafe { objc2::msg_send![&*workspace, accessibilityDisplayShouldReduceMotion] };
            *asked = Some((Instant::now(), reduce));
            reduce
        }
    }
}

/// The share of their time the map's and the edge light's animations take,
/// as `[settings.grid] motion` sets it, in f64 bits.
static TIME_SCALE: std::sync::atomic::AtomicU64 =
    std::sync::atomic::AtomicU64::new(0x3FF0_0000_0000_0000); // 1.0

pub fn set_time_scale(scale: f64) {
    TIME_SCALE.store(scale.to_bits(), std::sync::atomic::Ordering::Relaxed);
}

pub fn time_scale() -> f64 { f64::from_bits(TIME_SCALE.load(std::sync::atomic::Ordering::Relaxed)) }

/// The space between cells as the screen slides past them.
const GAP: f64 = 28.0;

fn color(r: f64, g: f64, b: f64, a: f64) -> CFRetained<CGColor> {
    CGColor::new_generic_rgb(r, g, b, a)
}

fn rect(x: f64, y: f64, w: f64, h: f64) -> CGRect {
    CGRect::new(CGPoint::new(x, y), CGSize::new(w, h))
}

fn set_contents(layer: &CALayer, image: &CGImage) {
    unsafe { layer.setContents(Some(&*(image as *const CGImage as *const AnyObject))) };
}

/// How long to wait before asking again for what did not come.
const RETRY: Duration = Duration::from_secs(2);

/// What ScreenCaptureKit can capture, fetched ahead of time: asking for it takes
/// longer than a slide can wait.
#[derive(Default)]
pub struct Shareable {
    /// When each display's wallpaper was last asked for.
    asked: HashMap<u32, Instant>,
    content: Option<Retained<SCShareableContent>>,
    windows: HashMap<u32, Retained<SCWindow>>,
    fetched: Option<Instant>,
    fetching: bool,
    /// Goes up when the displays change.
    epoch: u64,
    wallpapers: HashMap<u32, (CGRect, Image, SystemTime)>,
}

impl Shareable {
    pub fn has_content(&self) -> bool { self.content.is_some() }

    /// Whether what was fetched is older than `age`, and nothing is on its way.
    pub fn wants(&self, age: Duration) -> bool {
        // With no list at all there are no slides: ask again soon.
        let age = if self.content.is_some() {
            age
        } else {
            age.min(RETRY)
        };
        !self.fetching && self.fetched.is_none_or(|at| at.elapsed() >= age)
    }

    /// Fetch again at the next chance.
    pub fn expire(&mut self) { self.fetched = None; }

    /// Wait out the age before asking again, as after a fetch.
    pub fn defer(&mut self) { self.fetched = Some(Instant::now()); }

    /// The displays changed: drop the list and the wallpapers, which are of the
    /// displays as they were, and fetch again at the next chance.
    pub fn displays_changed(&mut self) {
        self.content = None;
        self.windows.clear();
        self.wallpapers.clear();
        self.epoch += 1;
        self.fetched = None;
        self.fetching = false;
    }

    pub fn refresh(&mut self, send: impl Fn(Note) + Send + 'static) {
        self.fetching = true;
        let epoch = self.epoch;
        let callback = RcBlock::new(move |content: *mut SCShareableContent, _: *mut NSError| {
            let content = unsafe { Retained::retain(content) };
            send(Note::Content(epoch, SendBox(content)));
        });
        unsafe {
            SCShareableContent::getShareableContentExcludingDesktopWindows_onScreenWindowsOnly_completionHandler(
                false, false, &callback,
            );
        }
    }

    /// Fetch the list of capturable windows, waiting at most `wait`.
    pub fn fetch_now(&mut self, wait: Duration) -> bool {
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        let callback = RcBlock::new(move |content: *mut SCShareableContent, _: *mut NSError| {
            let _ = tx.try_send(SendBox(unsafe { Retained::retain(content) }));
        });
        unsafe {
            SCShareableContent::getShareableContentExcludingDesktopWindows_onScreenWindowsOnly_completionHandler(
                false, false, &callback,
            );
        }
        let content = rx.recv_timeout(wait).ok().and_then(|content| content.0);
        let fetched = content.is_some();
        self.set_content(content);
        fetched
    }

    /// What `refresh` asked for, unless the displays changed since.
    pub fn refreshed(&mut self, epoch: u64, content: Option<Retained<SCShareableContent>>) {
        if epoch == self.epoch {
            self.fetching = false;
            self.set_content(content);
        }
    }

    fn set_content(&mut self, content: Option<Retained<SCShareableContent>>) {
        self.fetched = Some(Instant::now());
        if let Some(content) = content {
            self.windows = unsafe { content.windows() }
                .iter()
                .map(|w| (unsafe { w.windowID() }, w))
                .collect();
            self.content = Some(content);
        }
    }

    fn display(&self, id: u32) -> Option<Retained<SCDisplay>> {
        let content = self.content.as_ref()?;
        unsafe { content.displays() }.iter().find(|d| unsafe { d.displayID() } == id)
    }

    fn window(&self, id: u32) -> Option<Retained<SCWindow>> { self.windows.get(&id).cloned() }

    pub fn knows_window(&self, id: u32) -> bool { self.window(id).is_some() }

    /// The display's `rect` (in its own points, from its top left) as it is now,
    /// leaving out the windows `leave_out`. Waits at most `wait`.
    pub fn capture_display_now(
        &self,
        display: u32,
        rect: CGRect,
        scale: f64,
        leave_out: &[u32],
        wait: Duration,
    ) -> Option<Image> {
        let display = self.display(display)?;
        let leave_out: Vec<_> = leave_out.iter().filter_map(|&id| self.window(id)).collect();
        let leave_out = NSArray::from_retained_slice(&leave_out);
        let filter = unsafe {
            SCContentFilter::initWithDisplay_excludingWindows(
                SCContentFilter::alloc(),
                &display,
                &leave_out,
            )
        };
        let config = configuration(rect.size, scale);
        unsafe { config.setSourceRect(rect) };
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        let callback = RcBlock::new(move |image: *mut CGImage, _: *mut NSError| {
            let image = std::ptr::NonNull::new(image).map(|i| unsafe { CFRetained::retain(i) });
            let _ = tx.try_send(image.map(SendBox));
        });
        unsafe {
            SCScreenshotManager::captureImageWithFilter_configuration_completionHandler(
                &filter,
                &config,
                Some(&callback),
            );
        }
        rx.recv_timeout(wait).ok().flatten().map(|image| image.0)
    }

    /// The wallpaper behind the display's `rect`, kept from an earlier capture.
    pub fn wallpaper(&self, display: u32, rect: CGRect) -> Option<&Image> {
        self.wallpapers
            .get(&display)
            .filter(|(r, ..)| *r == rect)
            .map(|(_, image, _)| image)
    }

    /// Whether the display's wallpaper is from before the latest change.
    /// Not right after one was asked for, which may have failed.
    pub fn wallpaper_outdated(&self, display: u32) -> bool {
        self.asked.get(&display).is_none_or(|at| at.elapsed() >= RETRY)
            && self.wallpapers.get(&display).is_some_and(|(_, _, taken)| {
                wallpaper::outdated(*taken, wallpaper::changed_at(None), SystemTime::now())
            })
    }

    /// Whether the display's wallpaper is worth capturing again.
    pub fn wants_wallpaper(&self, display: u32, rect: CGRect) -> bool {
        self.wallpapers.get(&display).is_none_or(|(r, _, taken)| {
            *r != rect || wallpaper::stale(*taken, wallpaper::changed_at(None), SystemTime::now())
        })
    }

    /// Keep a capture asked for at `taken`, unless the displays changed since.
    pub fn set_wallpaper(
        &mut self,
        display: u32,
        rect: CGRect,
        image: Option<Image>,
        (epoch, taken): (u64, SystemTime),
    ) {
        if let Some(image) = image
            && epoch == self.epoch
            && self.wallpapers.get(&display).is_none_or(|(_, _, held)| *held <= taken)
        {
            self.wallpapers.insert(display, (rect, image, taken));
        }
    }

    /// Capture the wallpaper behind the display's `rect`. False when there is no
    /// wallpaper window to capture.
    pub fn capture_wallpaper(
        &mut self,
        display: u32,
        rect: CGRect,
        scale: f64,
        send: impl Fn(Note) + Send + 'static,
    ) -> bool {
        let Some(sc_display) = self.display(display) else {
            return false;
        };
        let Some(content) = &self.content else { return false };
        let frame = unsafe { sc_display.frame() };
        // The Dock draws each display's wallpaper in a window below everything.
        let wallpaper: Vec<_> = unsafe { content.windows() }
            .iter()
            .filter(|w| unsafe {
                w.windowLayer() < 0
                    && w.isOnScreen()
                    && w.frame() == frame
                    && w.title().is_some_and(|t| t.to_string().starts_with("Wallpaper"))
            })
            .collect();
        if wallpaper.is_empty() {
            return false;
        }
        let windows = NSArray::from_retained_slice(&wallpaper);
        let filter = unsafe {
            SCContentFilter::initWithDisplay_includingWindows(
                SCContentFilter::alloc(),
                &sc_display,
                &windows,
            )
        };
        let config = configuration(rect.size, scale);
        unsafe { config.setSourceRect(rect) };
        self.asked.insert(display, Instant::now());
        let asked = (self.epoch, SystemTime::now());
        let callback = RcBlock::new(move |image: *mut CGImage, _: *mut NSError| {
            let image = std::ptr::NonNull::new(image).map(|i| unsafe { CFRetained::retain(i) });
            send(Note::Wallpaper {
                display,
                rect,
                image: image.map(SendBox),
                asked,
            });
        });
        unsafe {
            SCScreenshotManager::captureImageWithFilter_configuration_completionHandler(
                &filter,
                &config,
                Some(&callback),
            );
        }
        true
    }

    /// Capture one window wherever it is, on screen or not. False when the
    /// window is not one ScreenCaptureKit knows yet.
    pub fn capture_window(
        &self,
        window: u32,
        size: CGSize,
        scale: f64,
        generation: u64,
        send: impl Fn(Note) + Send + 'static,
    ) -> bool {
        self.window_capture(window, size, scale, move |image| {
            send(Note::Window {
                generation,
                window,
                image: image.map(SendBox),
            })
        })
    }

    /// Start capturing one window as `capture_window` does, the image to come on
    /// the receiver; none when the window is not one ScreenCaptureKit knows yet.
    pub fn capture_window_soon(
        &self,
        window: u32,
        size: CGSize,
        scale: f64,
    ) -> Option<std::sync::mpsc::Receiver<Option<SendBox<Image>>>> {
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        self.window_capture(window, size, scale, move |image| {
            let _ = tx.try_send(image.map(SendBox));
        })
        .then_some(rx)
    }

    /// Capture one window wherever it is, handing the image to `done`. False
    /// when the window is not one ScreenCaptureKit knows yet.
    pub fn window_capture(
        &self,
        window: u32,
        size: CGSize,
        scale: f64,
        done: impl Fn(Option<Image>) + Send + 'static,
    ) -> bool {
        let Some(sc_window) = self.window(window) else {
            return false;
        };
        let filter = unsafe {
            SCContentFilter::initWithDesktopIndependentWindow(SCContentFilter::alloc(), &sc_window)
        };
        let config = configuration(size, scale);
        unsafe {
            config.setIgnoreShadowsSingleWindow(true);
            config.setScalesToFit(true);
            config.setPreservesAspectRatio(false);
        }
        let callback = RcBlock::new(move |image: *mut CGImage, _: *mut NSError| {
            done(std::ptr::NonNull::new(image).map(|i| unsafe { CFRetained::retain(i) }));
        });
        unsafe {
            SCScreenshotManager::captureImageWithFilter_configuration_completionHandler(
                &filter,
                &config,
                Some(&callback),
            );
        }
        true
    }
}

fn configuration(size: CGSize, scale: f64) -> Retained<SCStreamConfiguration> {
    let config = unsafe { SCStreamConfiguration::new() };
    unsafe {
        config.setWidth((size.width * scale).round().max(1.0) as usize);
        config.setHeight((size.height * scale).round().max(1.0) as usize);
        config.setShowsCursor(false);
        config.setCapturesAudio(false);
    }
    config
}

/// Where a move went.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// To another cell of the same grid, this many columns and rows away.
    Cells { dx: isize, dy: isize },
    /// To another grid, later or earlier in number.
    Grid { forward: bool },
}

/// A window of the cell moved to, in the overlay's coordinates.
pub struct Tile {
    pub frame: CGRect,
    pub image: Option<Image>,
    /// The window's size when it was captured.
    pub captured: CGSize,
}

/// A window carried along into the cell moved to: from where it was to where it
/// lands, in the overlay's coordinates. It stays put while the cells slide.
pub struct Carried {
    /// Its WindowServer id, to show it again at the size it lands at.
    pub window: Option<u32>,
    pub from: CGRect,
    pub to: CGRect,
    pub image: Option<Image>,
    pub captured: CGSize,
}

/// How a slide moves.
#[derive(Clone, Copy, Debug)]
pub struct Motion {
    /// Seconds; a spring takes this long to look settled.
    pub duration: f64,
    /// A cubic Bézier curve's control points; None for a spring.
    pub curve: Option<[f64; 4]>,
    /// How far the screen draws back halfway between cells, as a fraction.
    pub zoom: f64,
    /// The shares of `duration` spent drawing back and coming in again.
    pub zoom_out: f64,
    pub zoom_in: f64,
}

impl Motion {
    pub fn new(settings: &crate::common::config::GridMotionSettings) -> Self {
        Self {
            duration: settings.duration_ms.clamp(50.0, 10_000.0) / 1000.0,
            curve: settings.easing.curve(&settings.curve),
            zoom: settings.zoom.clamp(0.0, 0.5),
            zoom_out: settings.zoom_out_time,
            zoom_in: settings.zoom_in_time,
        }
    }
}

/// The overlay a slide plays on, covering the display below the menu bar.
pub struct Pan {
    generation: u64,
    frame: CGRect,
    root: Retained<CALayer>,
    /// Scales around the middle of the screen, for the zoom.
    camera: Retained<CALayer>,
    world: Retained<CALayer>,
    /// Where the cell last moved to lies in `world`; the slide heads there.
    offset: CGPoint,
    /// The last move's carried windows, replaced by the next move's.
    carried: Vec<(Option<u32>, Retained<CALayer>)>,
    /// Where cells already have a layer in `world`, by their offset in it.
    drawn: Vec<CGPoint>,
    size: CGSize,
    scale: f64,
    // The surface must be detached before its WindowServer window drops.
    _surface: WindowSurface,
    _window: CgsWindow,
}

impl Drop for Pan {
    fn drop(&mut self) {
        release_layer_tree(&self.root);
        CATransaction::flush();
    }
}

impl Pan {
    /// Cover `frame` with `from`, the screen as it was, before the windows move,
    /// with `held` where they were: the windows to be carried along, which
    /// `from` leaves out so that they do not show twice once they move.
    pub fn show(
        generation: u64,
        frame: CGRect,
        scale: f64,
        from: &CGImage,
        held: &[Carried],
    ) -> Result<Self, CgsWindowError> {
        let size = frame.size;
        let root = CALayer::layer();
        let camera = CALayer::layer();
        let world = CALayer::layer();
        let from_layer = CALayer::layer();
        with_disabled_actions(|| {
            root.setFrame(rect(0.0, 0.0, size.width, size.height));
            root.setContentsScale(scale);
            root.setGeometryFlipped(true);
            root.setMasksToBounds(true);
            root.setBackgroundColor(Some(&color(0.03, 0.03, 0.04, 1.0)));
            world.setAnchorPoint(CGPoint::new(0.0, 0.0));
            world.setPosition(CGPoint::new(0.0, 0.0));
            world.setBounds(rect(0.0, 0.0, size.width, size.height));
            from_layer.setFrame(rect(0.0, 0.0, size.width, size.height));
            from_layer.setContentsScale(scale);
            set_contents(&from_layer, from);
            world.addSublayer(&from_layer);
            camera.setFrame(rect(0.0, 0.0, size.width, size.height));
            camera.addSublayer(&world);
            root.addSublayer(&camera);
        });
        let window = CgsWindow::new_compositor(frame, 0.0)?;
        window.set_resolution(scale)?;
        window.set_level(NSPopUpMenuWindowLevel as i32)?;
        let surface = WindowSurface::new_scaled(window.id(), root.bounds(), &root, scale)?;
        let mut pan = Self {
            generation,
            frame,
            root,
            camera,
            world,
            offset: CGPoint::new(0.0, 0.0),
            carried: Vec::new(),
            drawn: vec![CGPoint::new(0.0, 0.0)],
            size,
            scale,
            _surface: surface,
            _window: window,
        };
        with_disabled_actions(|| {
            for c in held {
                let layer = pan.carried_layer(c);
                pan.camera.addSublayer(&layer);
                pan.carried.push((c.window, layer));
            }
        });
        pan._surface.flush();
        pan._window.order_above(None)?;
        CATransaction::flush();
        Ok(pan)
    }

    pub fn generation(&self) -> u64 { self.generation }

    /// Fade the overlay out over `duration`, `delay` seconds from now, uncovering
    /// the windows under it rather than leaving in one frame. The render server
    /// starts it, as it does the slide.
    pub fn fade_out(&self, delay: f64, duration: f64) {
        CATransaction::begin();
        CATransaction::setDisableActions(true);
        self.root.setOpacity(0.0);
        let fade = basic("opacity", &NSNumber::new_f64(1.0), duration, &timing());
        fade.setBeginTime(CACurrentMediaTime() + delay);
        fade.setFillMode(unsafe { kCAFillModeBackwards });
        self.root.addAnimation_forKey(&fade, Some(&NSString::from_str("opacity")));
        CATransaction::commit();
        CATransaction::flush();
    }

    /// Cross-fade carried `window` from how it looked where it was, covering
    /// its frame as it grows or shrinks, to `image`, how it looks at its new
    /// size, over `duration`.
    pub fn show_carried_as(&self, window: u32, image: &CGImage, duration: f64) {
        let Some((_, layer)) = self.carried.iter().find(|(id, _)| *id == Some(window)) else {
            return;
        };
        CATransaction::begin();
        CATransaction::setDisableActions(true);
        let before = unsafe { layer.presentationLayer() }
            .and_then(|shown| unsafe { shown.contents() })
            .or_else(|| unsafe { layer.contents() });
        set_contents(layer, image);
        if let Some(before) = before {
            let fade = basic("contents", &before, duration, &timing());
            layer.addAnimation_forKey(&fade, Some(&NSString::from_str("contents")));
        }
        CATransaction::commit();
        CATransaction::flush();
    }

    /// Whether a move on `frame` can go on from this slide.
    pub fn covers(&self, frame: CGRect) -> bool { self.frame == frame }

    /// Take over the slide for move `generation`, which goes on from where this
    /// one has got to.
    pub fn continue_as(&mut self, generation: u64) { self.generation = generation; }

    /// Slide (or fade) to the cell made of `wallpaper` and `tiles`, back to
    /// front, from wherever an earlier slide has got to. `shape` is the grid's
    /// rows and columns and the cell moved to, whose neighbours show the wallpaper when
    /// the screen draws back. Returns how long it takes, in seconds.
    pub fn run(
        &mut self,
        step: Step,
        shape: ((usize, usize), (usize, usize)),
        wallpaper: Option<&CGImage>,
        tiles: &[Tile],
        carried: &[Carried],
        motion: Motion,
    ) -> f64 {
        let duration = motion.duration;
        // A spring moves the screen; what moves with it eases as the default does.
        let timing = curve_timing(motion.curve.unwrap_or(DEFAULT_CURVE));
        let mut length = duration;
        let (w, h) = (self.size.width, self.size.height);
        if let Step::Cells { dx, dy } = step {
            self.offset.x += dx as f64 * (w + GAP);
            self.offset.y += dy as f64 * (h + GAP);
        }
        let offset = self.offset;
        let to = CALayer::layer();
        let mut moving = Vec::new();
        // One transaction: the layers must not reach the screen at their end
        // frames before their animations do.
        CATransaction::begin();
        CATransaction::setDisableActions(true);
        // A move during the fade out takes the overlay back.
        self.root.removeAnimationForKey(&NSString::from_str("opacity"));
        self.root.setOpacity(1.0);
        with_disabled_actions(|| {
            to.setFrame(rect(offset.x, offset.y, w, h));
            to.setMasksToBounds(true);
            to.setBackgroundColor(Some(&color(0.08, 0.08, 0.1, 1.0)));
            if let Some(image) = wallpaper {
                let back = CALayer::layer();
                back.setFrame(rect(0.0, 0.0, w, h));
                back.setContentsScale(self.scale);
                set_contents(&back, image);
                to.addSublayer(&back);
            }
            for tile in tiles {
                to.addSublayer(&self.tile_layer(tile.frame, tile.image.as_deref(), tile.captured));
            }
            if let Step::Cells { .. } = step {
                self.drawn.push(offset);
                if let Some(image) = wallpaper.filter(|_| motion.zoom > 0.0) {
                    self.fill_grid(shape, image);
                }
            }
            for (_, layer) in self.carried.drain(..) {
                layer.removeFromSuperlayer();
            }
            for c in carried {
                let layer = self.carried_layer(c);
                // Above the cells but under the camera: it draws back with them.
                self.camera.addSublayer(&layer);
                layer.setFrame(c.to);
                moving.push((c.window, layer, c.from));
            }
        });
        match step {
            Step::Cells { .. } => {
                let shown = unsafe { self.world.presentationLayer() }
                    .map_or_else(|| self.world.position(), |shown| shown.position());
                self.world.addSublayer(&to);
                self.world.setPosition(CGPoint::new(-offset.x, -offset.y));
                let from = point_value(shown);
                // Zoomed, the screen draws back, slides, and comes in again; a
                // slide carrying on an earlier one is drawn back already.
                let scale = self.shown_scale();
                // The slide starts near the end of drawing back and ends halfway
                // through coming in.
                let (back, ahead) = zoom_shares(motion);
                let end = (1.0 - 0.5 * ahead) * duration;
                let (delay, span) = match motion.zoom > 0.0 {
                    true if scale < 0.999 => (0.0, end),
                    true => (0.8 * back * duration, end - 0.8 * back * duration),
                    false => (0.0, duration),
                };
                let pan = match motion.curve {
                    Some(_) => basic("position", &from, span, &timing),
                    None => spring_animation("position", &from, span),
                };
                length = delay + pan.duration();
                if delay > 0.0 {
                    pan.setBeginTime(CACurrentMediaTime() + delay);
                    pan.setFillMode(unsafe { kCAFillModeBackwards });
                }
                self.world.addAnimation_forKey(&pan, Some(&NSString::from_str("position")));
                if motion.zoom > 0.0 {
                    self.dip(scale, motion.zoom.min(0.5), zoom_shares(motion), duration);
                    length = length.max(duration);
                }
            }
            Step::Grid { forward } => {
                // Another context: the next grid comes forward over this one,
                // or an earlier one settles back.
                self.world.addSublayer(&to);
                let lean = if forward { 0.94 } else { 1.06 };
                animate_with(&to, "opacity", &NSNumber::new_f64(0.0), duration, &timing);
                animate_with(
                    &to,
                    "transform.scale",
                    &NSNumber::new_f64(lean),
                    duration,
                    &timing,
                );
            }
        }
        for (window, layer, from) in moving {
            glide_with(&layer, from, duration, &timing);
            self.carried.push((window, layer));
        }
        CATransaction::commit();
        CATransaction::flush();
        length
    }

    /// Put the wallpaper in the grid's cells that have nothing yet, `shape`
    /// being its rows and columns and the cell at `self.offset`.
    fn fill_grid(
        &mut self,
        ((rows, columns), (row, column)): ((usize, usize), (usize, usize)),
        image: &CGImage,
    ) {
        let (w, h) = (self.size.width, self.size.height);
        for r in 0..rows {
            for c in 0..columns {
                let at = CGPoint::new(
                    self.offset.x + (c as f64 - column as f64) * (w + GAP),
                    self.offset.y + (r as f64 - row as f64) * (h + GAP),
                );
                if (r, c) == (row, column) || self.drawn.contains(&at) {
                    continue;
                }
                let layer = CALayer::layer();
                layer.setFrame(rect(at.x, at.y, w, h));
                layer.setContentsScale(self.scale);
                layer.setZPosition(-1.0);
                set_contents(&layer, image);
                self.world.addSublayer(&layer);
                self.drawn.push(at);
            }
        }
    }

    /// Draw the screen back by `zoom` and in again over `duration`, from the
    /// scale an earlier slide has left it at: back over the share `back` of the
    /// time, in over the last share `ahead`.
    fn dip(&self, shown: f64, zoom: f64, (back, ahead): (f64, f64), duration: f64) {
        let key = NSString::from_str("transform.scale");
        let animation = CAKeyframeAnimation::animationWithKeyPath(Some(&key));
        let far = 1.0 - zoom;
        let values = NSArray::from_retained_slice(&[shown, far, far, 1.0].map(NSNumber::new_f64));
        unsafe { animation.setValues(Some(&Retained::cast_unchecked::<NSArray>(values))) };
        let times = [0.0, back, 1.0 - ahead, 1.0].map(NSNumber::new_f64);
        animation.setKeyTimes(Some(&NSArray::from_retained_slice(&times)));
        let out = curve_timing([0.2, 0.0, 0.2, 1.0]);
        let hold = curve_timing([0.0, 0.0, 1.0, 1.0]);
        let come_in = curve_timing([0.45, 0.0, 0.55, 1.0]);
        animation.setTimingFunctions(Some(&NSArray::from_retained_slice(&[out, hold, come_in])));
        animation.setDuration(duration);
        animation.setPreferredFrameRateRange(CAFrameRateRange::new(60.0, 120.0, 120.0));
        self.camera.addAnimation_forKey(&animation, Some(&key));
    }

    /// The camera's scale on screen, partway through a zoom or at rest.
    fn shown_scale(&self) -> f64 {
        let key = NSString::from_str("transform.scale");
        unsafe { self.camera.presentationLayer() }
            .and_then(|shown| shown.valueForKeyPath(&key))
            .and_then(|value| value.downcast::<NSNumber>().ok())
            .map_or(1.0, |value| value.as_f64())
    }

    /// A carried window over the cells, at where it was. As its frame grows or
    /// shrinks, its capture keeps its proportions and covers the frame, cut to
    /// it, rather than stretching.
    fn carried_layer(&self, c: &Carried) -> Retained<CALayer> {
        let layer = self.tile_layer(c.from, c.image.as_deref(), c.captured);
        layer.setZPosition(10.0);
        unsafe { layer.setContentsGravity(objc2_quartz_core::kCAGravityResizeAspectFill) };
        layer.setMasksToBounds(true);
        layer
    }

    fn tile_layer(
        &self,
        frame: CGRect,
        image: Option<&CGImage>,
        captured: CGSize,
    ) -> Retained<CALayer> {
        let layer = CALayer::layer();
        layer.setFrame(frame);
        layer.setContentsScale(self.scale);
        let same_size = (captured.width - frame.size.width).abs() < 2.0
            && (captured.height - frame.size.height).abs() < 2.0;
        match image {
            Some(image) if same_size => set_contents(&layer, image),
            _ => {
                // Not captured in time, or captured at another size while hidden:
                // a plain card where the window will be, what was captured at its
                // own size in its corner, as the window shows it until it redraws.
                layer.setBackgroundColor(Some(&color(0.16, 0.16, 0.19, 0.95)));
                layer.setCornerRadius(12.0);
                layer.setMasksToBounds(true);
                if let Some(image) = image {
                    let inner = CALayer::layer();
                    inner.setFrame(rect(0.0, 0.0, captured.width, captured.height));
                    inner.setContentsScale(self.scale);
                    set_contents(&inner, image);
                    layer.addSublayer(&inner);
                }
            }
        }
        layer
    }
}

fn point_value(point: CGPoint) -> Retained<NSValue> { unsafe { NSValue::valueWithPoint(point) } }

fn rect_value(rect: CGRect) -> Retained<NSValue> { unsafe { NSValue::valueWithRect(rect) } }

/// The shares of a slide's time spent drawing back and coming in, each at least
/// a tenth and together at most the whole.
fn zoom_shares(motion: Motion) -> (f64, f64) {
    let back = motion.zoom_out.clamp(0.1, 0.9);
    let ahead = motion.zoom_in.clamp(0.1, 0.9);
    let over = (back + ahead).max(1.0);
    (back / over, ahead / over)
}

/// Quick to start, settling gently: the screen is pushed, not dragged.
const DEFAULT_CURVE: [f64; 4] = [0.3, 0.0, 0.2, 1.0];

fn curve_timing([x1, y1, x2, y2]: [f64; 4]) -> Retained<CAMediaTimingFunction> {
    CAMediaTimingFunction::functionWithControlPoints(x1 as f32, y1 as f32, x2 as f32, y2 as f32)
}

fn timing() -> Retained<CAMediaTimingFunction> { curve_timing(DEFAULT_CURVE) }

/// Animate `key` of `layer`, already at its new value, from `from`.
fn animate(layer: &CALayer, key: &str, from: &AnyObject, duration: f64) {
    animate_with(layer, key, from, duration, &timing());
}

fn animate_with(
    layer: &CALayer,
    key: &str,
    from: &AnyObject,
    duration: f64,
    timing: &CAMediaTimingFunction,
) {
    layer.addAnimation_forKey(
        &basic(key, from, duration, timing),
        Some(&NSString::from_str(key)),
    );
}

/// `key` from `from` over `duration`, along `timing`.
fn basic(
    key: &str,
    from: &AnyObject,
    duration: f64,
    timing: &CAMediaTimingFunction,
) -> Retained<CABasicAnimation> {
    let animation = CABasicAnimation::animationWithKeyPath(Some(&NSString::from_str(key)));
    unsafe { animation.setFromValue(Some(from)) };
    animation.setDuration(duration);
    animation.setTimingFunction(Some(timing));
    animation.setPreferredFrameRateRange(CAFrameRateRange::new(60.0, 120.0, 120.0));
    animation
}

/// `key` from `from` on a spring that looks settled after `duration`; it runs
/// on until it is still.
fn spring_animation(key: &str, from: &AnyObject, duration: f64) -> Retained<CABasicAnimation> {
    let animation = CASpringAnimation::initWithPerceptualDuration_bounce(
        CASpringAnimation::alloc(),
        duration,
        0.2,
    );
    animation.setKeyPath(Some(&NSString::from_str(key)));
    unsafe { animation.setFromValue(Some(from)) };
    animation.setDuration(animation.settlingDuration());
    animation.setPreferredFrameRateRange(CAFrameRateRange::new(60.0, 120.0, 120.0));
    Retained::into_super(animation)
}

/// Move `layer`, already at its new frame, from `from`.
fn glide(layer: &CALayer, from: CGRect, duration: f64) {
    glide_with(layer, from, duration, &timing());
}

fn glide_with(layer: &CALayer, from: CGRect, duration: f64, timing: &CAMediaTimingFunction) {
    let center = CGPoint::new(
        from.origin.x + from.size.width / 2.0,
        from.origin.y + from.size.height / 2.0,
    );
    animate_with(layer, "position", &point_value(center), duration, timing);
    animate_with(
        layer,
        "bounds",
        &rect_value(rect(0.0, 0.0, from.size.width, from.size.height)),
        duration,
        timing,
    );
}

/// What the grid map shows.
#[derive(Clone, Debug, PartialEq)]
pub struct HudView {
    /// 0-based.
    pub grid: usize,
    pub rows: usize,
    pub columns: usize,
    /// The current cell, row and column.
    pub cell: (usize, usize),
    /// Which cells have windows, row by row.
    pub occupied: Vec<bool>,
    /// Where each cell's tiles lie, as shares of the cell, row by row.
    pub tiles: Vec<Vec<CGRect>>,
    /// The cell the move left, when it was in the same grid.
    pub from: Option<(usize, usize)>,
}

const HUD_CELL: f64 = 34.0;
const HUD_GAP: f64 = 5.0;
const HUD_PAD: f64 = 14.0;
const HUD_NUMBER: f64 = 26.0;
/// The current cell's ring, and how far the tiles sit in from their cell's
/// edge and apart.
const HUD_RING: f64 = 1.5;
const HUD_TILE_INSET: f64 = 2.0;

/// Draw a map cell's tiles, given as shares of the cell, in place of those it had.
fn draw_tiles(cell: &CALayer, tiles: &[CGRect]) {
    // Dropped all at once: removing them one by one while going through the
    // list changes the list under the enumeration, which panics.
    unsafe { cell.setSublayers(None) };
    let size = cell.bounds().size;
    let (w, h) = (
        size.width - 2.0 * HUD_TILE_INSET,
        size.height - 2.0 * HUD_TILE_INSET,
    );
    for tile in tiles {
        let x0 = HUD_TILE_INSET + (tile.origin.x * w).round();
        let y0 = HUD_TILE_INSET + (tile.origin.y * h).round();
        let x1 = HUD_TILE_INSET + ((tile.origin.x + tile.size.width) * w).round();
        let y1 = HUD_TILE_INSET + ((tile.origin.y + tile.size.height) * h).round();
        let layer = CALayer::layer();
        // Half a point in on each side leaves a point between neighbours.
        layer.setFrame(rect(
            x0 + 0.5,
            y0 + 0.5,
            (x1 - x0 - 1.0).max(1.0),
            (y1 - y0 - 1.0).max(1.0),
        ));
        layer.setCornerRadius(1.5);
        layer.setContentsScale(cell.contentsScale());
        layer.setBackgroundColor(Some(&color(1.0, 1.0, 1.0, 0.55)));
        cell.addSublayer(&layer);
    }
}

/// The grid map: the grid's number beside its cells, each with its tiles as they
/// lie, and a ring round the current one, shown a moment after each move.
pub struct Hud {
    generation: u64,
    display: u32,
    root: Retained<CALayer>,
    content: Retained<CALayer>,
    number: Retained<CATextLayer>,
    cells: Vec<Retained<CALayer>>,
    highlight: Retained<CALayer>,
    shape: (usize, usize),
    grid: usize,
    // The surface must be detached before its WindowServer window drops.
    _surface: WindowSurface,
    _window: CgsWindow,
}

impl Drop for Hud {
    fn drop(&mut self) {
        release_layer_tree(&self.root);
        CATransaction::flush();
    }
}

impl Hud {
    /// Show the map on the display with id `display`, whose usable area is `screen`.
    pub fn show(
        generation: u64,
        display: u32,
        screen: CGRect,
        scale: f64,
        view: &HudView,
    ) -> Result<Self, CgsWindowError> {
        let aspect = screen.size.width / screen.size.height.max(1.0);
        let cell_size = CGSize::new(HUD_CELL, (HUD_CELL / aspect).round());
        let (rows, columns) = (view.rows as f64, view.columns as f64);
        let map_w = columns * cell_size.width + (columns - 1.0) * HUD_GAP;
        let map_h = rows * cell_size.height + (rows - 1.0) * HUD_GAP;
        let size = CGSize::new(HUD_PAD * 2.0 + HUD_NUMBER + 8.0 + map_w, HUD_PAD * 2.0 + map_h);
        let frame = rect(
            (screen.origin.x + (screen.size.width - size.width) / 2.0).round(),
            (screen.origin.y + screen.size.height * 0.82 - size.height).round(),
            size.width,
            size.height,
        );
        let root = CALayer::layer();
        let content = CALayer::layer();
        let number = CATextLayer::layer();
        let highlight = CALayer::layer();
        let mut cells = Vec::new();
        with_disabled_actions(|| {
            root.setFrame(rect(0.0, 0.0, size.width, size.height));
            root.setContentsScale(scale);
            root.setGeometryFlipped(true);
            root.setBackgroundColor(Some(&color(0.07, 0.07, 0.09, 0.62)));
            root.setCornerRadius(14.0);
            content.setFrame(rect(0.0, 0.0, size.width, size.height));
            number.setFrame(rect(HUD_PAD, (size.height - 30.0) / 2.0, HUD_NUMBER, 30.0));
            number.setContentsScale(scale);
            let font = NSFont::boldSystemFontOfSize(22.0);
            unsafe {
                number.setFont(Some(&*(Retained::as_ptr(&font) as *const CFType)));
                number.setAlignmentMode(objc2_quartz_core::kCAAlignmentCenter);
            }
            number.setFontSize(22.0);
            number.setForegroundColor(Some(&color(1.0, 1.0, 1.0, 0.92)));
            content.addSublayer(&number);
            let left = HUD_PAD + HUD_NUMBER + 8.0;
            for row in 0..view.rows {
                for column in 0..view.columns {
                    let cell = CALayer::layer();
                    cell.setFrame(rect(
                        left + column as f64 * (cell_size.width + HUD_GAP),
                        HUD_PAD + row as f64 * (cell_size.height + HUD_GAP),
                        cell_size.width,
                        cell_size.height,
                    ));
                    cell.setCornerRadius(3.0);
                    content.addSublayer(&cell);
                    cells.push(cell);
                }
            }
            highlight.setCornerRadius(4.0);
            highlight.setBorderWidth(HUD_RING);
            highlight.setBorderColor(Some(&NSColor::controlAccentColor().CGColor()));
            content.addSublayer(&highlight);
            root.addSublayer(&content);
        });
        let window = CgsWindow::new_compositor(frame, 14.0)?;
        window.set_resolution(scale)?;
        window.set_level(NSPopUpMenuWindowLevel as i32 + 1)?;
        window.set_blur(20, None)?;
        let surface = WindowSurface::new_scaled(window.id(), root.bounds(), &root, scale)?;
        let mut hud = Self {
            generation,
            display,
            root,
            content,
            number,
            cells,
            highlight,
            shape: (view.rows, view.columns),
            grid: view.grid,
            _surface: surface,
            _window: window,
        };
        hud.draw(view, true);
        hud._surface.flush();
        hud._window.order_above(None)?;
        CATransaction::flush();
        Ok(hud)
    }

    pub fn generation(&self) -> u64 { self.generation }

    /// Hide the map, or show it again, at once: a capture of the screen must not
    /// show it.
    pub fn set_visible(&self, visible: bool) {
        let _ = self._window.set_alpha(if visible { 1.0 } else { 0.0 });
    }

    /// Whether this map can show `view` on `display` in place.
    pub fn fits(&self, display: u32, view: &HudView) -> bool {
        self.display == display && self.shape == (view.rows, view.columns)
    }

    /// Show `view`, the move it made played on the map.
    pub fn update(&mut self, generation: u64, view: &HudView) {
        self.generation = generation;
        with_disabled_actions(|| {
            self.root.removeAllAnimations();
            self.root.setOpacity(1.0);
        });
        self.draw(view, false);
        CATransaction::flush();
    }

    /// The ring round cell `(row, column)`, just outside it.
    fn cell_frame(&self, (row, column): (usize, usize)) -> CGRect {
        self.cells
            .get(row * self.shape.1 + column)
            .map_or_else(CGRect::default, |cell| {
                let f = cell.frame();
                rect(
                    f.origin.x - HUD_RING,
                    f.origin.y - HUD_RING,
                    f.size.width + 2.0 * HUD_RING,
                    f.size.height + 2.0 * HUD_RING,
                )
            })
    }

    fn draw(&mut self, view: &HudView, first: bool) {
        let grid_changed = view.grid != self.grid;
        let forward = view.grid > self.grid;
        self.grid = view.grid;
        let to = self.cell_frame(view.cell);
        CATransaction::begin();
        CATransaction::setDisableActions(true);
        let text = CFString::from_str(&(view.grid + 1).to_string());
        unsafe { self.number.setString(Some(&*(text.as_ref() as *const _))) };
        for (index, cell) in self.cells.iter().enumerate() {
            let tiles = view.tiles.get(index).map_or(&[][..], Vec::as_slice);
            // Windows with no tile, all floating, still light the cell.
            let lit = tiles.is_empty() && view.occupied.get(index).copied().unwrap_or(false);
            cell.setBackgroundColor(Some(&color(1.0, 1.0, 1.0, if lit { 0.34 } else { 0.12 })));
            draw_tiles(cell, tiles);
        }
        let from = unsafe { self.highlight.presentationLayer() }.map(|l| l.frame());
        self.highlight.setFrame(to);
        // Motion off: the map shows where the move went at once.
        let time = 0.2 * time_scale();
        if time > 0.0 {
            if grid_changed && !first {
                // Another grid: the map comes in from the side it lies on.
                let shift = if forward { 14.0 } else { -14.0 };
                let at = self.content.position();
                animate(
                    &self.content,
                    "position",
                    &point_value(CGPoint::new(at.x + shift, at.y)),
                    time,
                );
                animate(&self.content, "opacity", &NSNumber::new_f64(0.2), time);
            } else {
                let from = match (first, view.from) {
                    (true, Some(cell)) => Some(self.cell_frame(cell)),
                    (true, None) => None,
                    (false, _) => from.filter(|f| f.size.width > 0.0),
                };
                if let Some(from) = from {
                    glide(&self.highlight, from, time);
                }
            }
        }
        CATransaction::commit();
    }

    /// Fade the map out; it is dropped after.
    pub fn fade(&self) {
        CATransaction::begin();
        CATransaction::setDisableActions(true);
        self.root.setOpacity(0.0);
        // A zero duration would be Core Animation's default, not none.
        if time_scale() > 0.0 {
            animate(
                &self.root,
                "opacity",
                &NSNumber::new_f64(1.0),
                0.18 * time_scale(),
            );
        }
        CATransaction::commit();
        CATransaction::flush();
    }
}

#[cfg(test)]
mod map_tests {
    use super::*;

    #[test]
    fn number_keys_are_read_on_the_top_row_and_the_keypad() {
        // The flag that lets the Overview take them is global, so it is not
        // set here: other tests read keys meanwhile.
        assert_eq!(number_key(18), Some(1));
        assert_eq!(number_key(26), Some(7));
        assert_eq!(number_key(25), Some(9));
        assert_eq!(number_key(83), Some(1), "the keypad");
        assert_eq!(number_key(92), Some(9));
        assert_eq!(number_key(29), None, "0 is no grid");
        assert_eq!(number_key(53), None);
        assert_eq!(grid_number_key(26), None, "the numbers are not open");
    }

    #[test]
    fn a_map_cell_draws_its_tiles_again_in_place_of_the_old() {
        let cell = CALayer::layer();
        cell.setFrame(rect(0.0, 0.0, 34.0, 22.0));
        let halves = [rect(0.0, 0.0, 0.5, 1.0), rect(0.5, 0.0, 0.5, 1.0)];
        draw_tiles(&cell, &halves);
        draw_tiles(&cell, &halves);
        assert_eq!(unsafe { cell.sublayers() }.map_or(0, |l| l.count()), 2);
        draw_tiles(&cell, &[]);
        assert_eq!(unsafe { cell.sublayers() }.map_or(0, |l| l.count()), 0);
    }
}
