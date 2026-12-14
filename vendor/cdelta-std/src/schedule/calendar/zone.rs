use super::{
    ScheduleError,
    civil::{END, FIRST},
};

static DATA: &[u8] = include_bytes!("tzdb.bin");

pub struct Zone {
    initial: i64,
    transitions: &'static [u8],
}

pub struct Segment {
    pub end: i64,
    pub offset: i64,
    pub skip_until: i64,
}

fn read_u32(bytes: &[u8]) -> u32 {
    u32::from_le_bytes(bytes[..4].try_into().unwrap())
}

pub fn version() -> &'static str {
    std::str::from_utf8(&DATA[1..1 + usize::from(DATA[0])]).unwrap()
}

impl Zone {
    pub fn parse(name: &str) -> Result<Self, ScheduleError> {
        if name == "UTC" {
            return Ok(Self {
                initial: 0,
                transitions: &[],
            });
        }
        let length = 1 + usize::from(DATA[0]);
        let rest = &DATA[length..];
        let size = read_u32(rest) as usize;
        let (mut names, records) = rest[4..].split_at(size);
        while let Some((&length, next)) = names.split_first() {
            let length = usize::from(length);
            let (key, remainder) = next.split_at(length);
            let pointer = read_u32(remainder) as usize;
            if key == name.as_bytes() {
                let start = &records[pointer..];
                let count = usize::from(u16::from_le_bytes(start[4..6].try_into().unwrap()));
                return Ok(Self {
                    initial: i64::from(read_u32(start) as i32),
                    transitions: &start[6..6 + 12 * count],
                });
            }
            names = &remainder[4..];
        }
        Err(ScheduleError::new("unknown IANA time zone"))
    }

    fn transition(&self, index: usize) -> (i64, i64) {
        let bytes = &self.transitions[index * 12..];
        let at = i64::from_le_bytes(bytes[..8].try_into().unwrap());
        (at, i64::from(read_u32(&bytes[8..]) as i32))
    }

    pub fn segment(&self, time: i64) -> Segment {
        let mut low = 0;
        let count = self.transitions.len() / 12;
        let mut high = count;
        while low < high {
            let mid = low + (high - low) / 2;
            if self.transition(mid).0 <= time {
                low = mid + 1;
            } else {
                high = mid;
            }
        }
        let end = if low < count {
            self.transition(low).0
        } else {
            END
        };
        if low == 0 {
            return Segment {
                end,
                offset: self.initial,
                skip_until: FIRST,
            };
        }
        let (at, offset) = self.transition(low - 1);
        let previous = if low == 1 {
            self.initial
        } else {
            self.transition(low - 2).1
        };
        Segment {
            end,
            offset,
            skip_until: at + (previous - offset).max(0),
        }
    }
}
