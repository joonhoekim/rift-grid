//! Keep this query client-side so it works with an already running rift-grid.
use rift_protocol::{DisplayData, WorkspaceData};
use rift_wm::ipc::RiftMachClient;
use serde::Serialize;

#[derive(Serialize)]
pub(super) struct DesktopDisplay {
    #[serde(flatten)]
    display: DisplayData,
    workspaces: Vec<WorkspaceData>,
}

pub(super) fn query() -> Result<Vec<DesktopDisplay>, String> {
    let client = RiftMachClient::connect().map_err(|e| e.to_string())?;
    let displays = client.get_displays().map_err(|e| e.to_string())?;
    collect(displays, |uuid| {
        client.get_workspaces_for_display(uuid).map_err(|e| format!("{uuid}: {e}"))
    })
}

fn collect(
    displays: Vec<DisplayData>,
    mut fetch: impl FnMut(&str) -> Result<Vec<WorkspaceData>, String>,
) -> Result<Vec<DesktopDisplay>, String> {
    displays
        .into_iter()
        .map(|display| {
            // A display without a current macOS Space cannot be queried by UUID.
            let mut workspaces = if display.space.is_some() {
                fetch(&display.uuid)?
            } else {
                Vec::new()
            };
            workspaces.retain(|ws| ws.is_active || !ws.windows.is_empty());
            Ok(DesktopDisplay { display, workspaces })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn display(uuid: &str, space: Option<u64>) -> DisplayData {
        serde_json::from_value(json!({
            "uuid": uuid, "screen_id": 1, "space": space,
            "frame": {"origin":{"x":0,"y":0},"size":{"width":800,"height":600}},
            "is_active_space": true, "is_active_context": false,
            "active_space_ids": [], "inactive_space_ids": []
        }))
        .unwrap()
    }

    #[test]
    fn keeps_empty_active_cells_and_background_windows_with_their_display() {
        let displays = vec![
            display("a", Some(1)),
            display("b", Some(2)),
            display("c", None),
        ];
        let result = collect(displays, |uuid| {
            assert_ne!(uuid, "c");
            let mut ws = json!({
                "id": uuid, "index": 0, "name": "1·0,0", "layout_mode":"bsp",
                "is_active": false, "window_count": 0, "windows": []
            });
            let empty = ws.clone();
            if uuid == "a" {
                ws["is_active"] = json!(true);
            } else {
                ws["window_count"] = json!(1);
                ws["windows"] = json!([{
                    "id":{"pid":42,"idx":7}, "title":"example",
                    "frame": display("b", Some(2)).frame,
                    "is_floating":false, "is_focused":false
                }]);
            }
            Ok(serde_json::from_value(json!([empty, ws])).unwrap())
        })
        .unwrap();
        let data = serde_json::to_value(result).unwrap();
        assert_eq!(data[0]["uuid"], "a");
        assert_eq!(data[0]["workspaces"].as_array().unwrap().len(), 1);
        assert_eq!(data[0]["workspaces"][0]["is_active"], true);
        assert_eq!(data[1]["workspaces"][0]["windows"][0]["id"]["idx"], 7);
        assert_eq!(data[2]["workspaces"], json!([]));
    }

    #[test]
    fn a_failed_display_query_fails_the_whole_listing() {
        let displays = vec![display("a", Some(1)), display("b", Some(2))];
        assert!(
            collect(displays, |uuid| match uuid {
                "a" => Ok(vec![]),
                _ => Err("disconnected".into()),
            })
            .is_err()
        );
    }
}
