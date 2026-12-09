//! Cells by where they are, as in subline: columns right of the middle cell
//! and rows above it. The middle cell is `0,0` whatever the grid's size, so a
//! grid of three by three runs from `-1,1` at the top left to `1,-1` at the
//! bottom right. Grids have odd sides, so every grid has a middle cell.

use std::fmt;
use std::str::FromStr;

use serde::de::{self, Deserializer, SeqAccess, Visitor};
use serde::ser::{SerializeSeq, SerializeStruct, Serializer};
use serde::{Deserialize, Serialize};

/// A cell's place in its grid: `x` columns right of the middle cell, `y` rows
/// above it. Written `x,y`, or `[x, y]` in a file.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct CellAt {
    pub x: i32,
    pub y: i32,
}

impl CellAt {
    pub const MIDDLE: CellAt = CellAt { x: 0, y: 0 };

    pub fn new(x: i32, y: i32) -> Self { Self { x, y } }

    /// The place of the cell at `index`, counted row by row from the top left,
    /// in a grid of `rows` x `columns`.
    pub fn of_index(index: usize, rows: usize, columns: usize) -> Self {
        let (row, column) = (index / columns.max(1), index % columns.max(1));
        Self {
            x: column as i32 - (columns / 2) as i32,
            y: (rows / 2) as i32 - row as i32,
        }
    }

    /// The index, counted row by row from the top left, of the cell at this
    /// place in a grid of `rows` x `columns`; none outside it.
    pub fn index(self, rows: usize, columns: usize) -> Option<usize> {
        let column = usize::try_from(self.x + (columns / 2) as i32).ok()?;
        let row = usize::try_from((rows / 2) as i32 - self.y).ok()?;
        (column < columns && row < rows).then_some(row * columns + column)
    }
}

impl fmt::Display for CellAt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { write!(f, "{},{}", self.x, self.y) }
}

impl FromStr for CellAt {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let error = || format!("a cell is x,y from the middle cell, as -1,1, not \"{s}\"");
        let (x, y) = s.split_once(',').ok_or_else(error)?;
        let number = |n: &str| n.trim().parse::<i32>().map_err(|_| error());
        Ok(Self { x: number(x)?, y: number(y)? })
    }
}

impl Serialize for CellAt {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut seq = serializer.serialize_seq(Some(2))?;
        seq.serialize_element(&self.x)?;
        seq.serialize_element(&self.y)?;
        seq.end()
    }
}

impl<'de> Deserialize<'de> for CellAt {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Place;
        impl<'de> Visitor<'de> for Place {
            type Value = CellAt;

            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a cell as [x, y] or \"x,y\", from the middle cell")
            }

            fn visit_str<E: de::Error>(self, s: &str) -> Result<CellAt, E> {
                s.parse().map_err(E::custom)
            }

            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<CellAt, A::Error> {
                let x = seq.next_element()?.ok_or_else(|| de::Error::invalid_length(0, &self))?;
                let y = seq.next_element()?.ok_or_else(|| de::Error::invalid_length(1, &self))?;
                if seq.next_element::<de::IgnoredAny>()?.is_some() {
                    return Err(de::Error::invalid_length(3, &self));
                }
                Ok(CellAt { x, y })
            }
        }
        deserializer.deserialize_any(Place)
    }
}

/// Where `LayoutCommand::Cell` goes: the cell at `at` of grid `grid`
/// (1-based), or of the grid on screen.
///
/// In a file, `{ cell = [1, -1] }` for the grid on screen, or
/// `{ cell = { at = [1, -1], grid = 2 } }`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CellTarget {
    pub at: CellAt,
    pub grid: Option<usize>,
}

impl Serialize for CellTarget {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self.grid {
            None => self.at.serialize(serializer),
            Some(grid) => {
                let mut table = serializer.serialize_struct("CellTarget", 2)?;
                table.serialize_field("at", &self.at)?;
                table.serialize_field("grid", &grid)?;
                table.end()
            }
        }
    }
}

impl<'de> Deserialize<'de> for CellTarget {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Table {
            at: CellAt,
            #[serde(default)]
            grid: Option<usize>,
        }
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Input {
            At(CellAt),
            Table(Table),
        }
        match Input::deserialize(deserializer).map_err(|_| {
            de::Error::custom("a cell is [x, y] or { at = [x, y], grid = N }, x,y from the middle")
        })? {
            Input::At(at) => Ok(Self { at, grid: None }),
            Input::Table(Table { at, grid }) => Ok(Self { at, grid }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_middle_is_zero_and_y_goes_up() {
        assert_eq!(CellAt::of_index(4, 3, 3), CellAt::MIDDLE);
        assert_eq!(CellAt::of_index(0, 3, 3), CellAt::new(-1, 1));
        assert_eq!(CellAt::of_index(8, 3, 3), CellAt::new(1, -1));
        assert_eq!(CellAt::of_index(12, 5, 5), CellAt::MIDDLE);
        assert_eq!(CellAt::of_index(0, 5, 5), CellAt::new(-2, 2));
        assert_eq!(CellAt::of_index(0, 1, 1), CellAt::MIDDLE);
    }

    #[test]
    fn a_place_comes_back_to_its_index_and_none_lies_outside() {
        for (rows, columns) in [(1, 1), (3, 3), (3, 5), (5, 5), (9, 7)] {
            for index in 0..rows * columns {
                let at = CellAt::of_index(index, rows, columns);
                assert_eq!(at.index(rows, columns), Some(index), "{at} of {rows}x{columns}");
            }
        }
        assert_eq!(CellAt::new(2, 0).index(3, 3), None);
        assert_eq!(CellAt::new(0, -2).index(3, 3), None);
        assert_eq!(CellAt::new(2, 0).index(3, 5), Some(9));
    }

    #[test]
    fn a_place_reads_as_text_and_as_a_pair() {
        assert_eq!("-1,1".parse::<CellAt>(), Ok(CellAt::new(-1, 1)));
        assert_eq!(" 2 , -3 ".parse::<CellAt>(), Ok(CellAt::new(2, -3)));
        assert!("1".parse::<CellAt>().is_err());
        assert!("a,b".parse::<CellAt>().is_err());
        assert_eq!(CellAt::new(-1, 1).to_string(), "-1,1");
        assert_eq!(
            serde_json::from_str::<CellAt>("[1,-1]").unwrap(),
            CellAt::new(1, -1)
        );
        assert_eq!(
            serde_json::from_str::<CellAt>("\"1,-1\"").unwrap(),
            CellAt::new(1, -1)
        );
        assert!(serde_json::from_str::<CellAt>("[1,-1,0]").is_err());
        assert_eq!(serde_json::to_string(&CellAt::new(1, -1)).unwrap(), "[1,-1]");
    }

    #[test]
    fn a_target_is_a_place_or_a_place_in_a_grid() {
        let here = CellTarget {
            at: CellAt::new(1, -1),
            grid: None,
        };
        let there = CellTarget {
            at: CellAt::new(1, -1),
            grid: Some(2),
        };
        assert_eq!(serde_json::from_str::<CellTarget>("[1,-1]").unwrap(), here);
        assert_eq!(
            serde_json::from_str::<CellTarget>(r#"{"at":[1,-1],"grid":2}"#).unwrap(),
            there
        );
        assert_eq!(
            serde_json::from_str::<CellTarget>(r#"{"at":"1,-1"}"#).unwrap(),
            here
        );
        for target in [here, there] {
            let json = serde_json::to_string(&target).unwrap();
            assert_eq!(serde_json::from_str::<CellTarget>(&json).unwrap(), target);
        }
        assert!(serde_json::from_str::<CellTarget>(r#"{"at":[1,-1],"grd":2}"#).is_err());
    }
}
