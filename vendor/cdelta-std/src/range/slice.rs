use super::Range;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SliceError {
    ZeroStep,
    Overflow,
}

impl SliceError {
    pub fn message(self) -> &'static str {
        match self {
            Self::ZeroStep => "range slice step cannot be zero",
            Self::Overflow => "range slice bounds or step do not fit in int",
        }
    }
}

impl Range {
    pub fn slice(
        self,
        start: Option<i64>,
        stop: Option<i64>,
        step: Option<i64>,
    ) -> Result<Self, SliceError> {
        let stride = step.unwrap_or(1);
        if stride == 0 {
            return Err(SliceError::ZeroStep);
        }
        let length = i128::from(self.len());
        let (minimum, maximum, first, last) = if stride > 0 {
            (0, length, 0, length)
        } else {
            (-1, length - 1, length - 1, -1)
        };
        let normalize = |index: i64| {
            let index = i128::from(index);
            let translated = if index < 0 { index + length } else { index };
            translated.clamp(minimum, maximum)
        };
        let range_step = i128::from(self.step);
        let boundary = |index| i128::from(self.start) + range_step * index;
        let checked = |value| i64::try_from(value).map_err(|_| SliceError::Overflow);
        Ok(Self {
            start: checked(boundary(start.map_or(first, normalize)))?,
            stop: checked(boundary(stop.map_or(last, normalize)))?,
            step: checked(range_step * i128::from(stride))?,
        })
    }
}
