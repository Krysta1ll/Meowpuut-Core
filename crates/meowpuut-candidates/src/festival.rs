/// A festival whose skin the window puts on by itself, whatever is worn the rest of the year.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Festival {
    /// 聖誕, 10 to 27 December.
    Christmas = 1,
    /// 「回家」, 28 December to 1 January.
    Home = 2,
}

impl Festival {
    /// Its first and last day, as month and day.
    #[must_use]
    pub fn days(self) -> [(u32, u32); 2] {
        match self {
            Self::Christmas => [(12, 10), (12, 27)],
            Self::Home => [(12, 28), (1, 1)],
        }
    }

    /// The festival on a local day, and the year it is named after: the New Year's is the one that begins.
    #[must_use]
    pub fn on(year: i32, month: u32, day: u32) -> Option<(Self, i32)> {
        match (month, day) {
            (12, 10..=27) => Some((Self::Christmas, year)),
            (12, 28..=31) => Some((Self::Home, year + 1)),
            (1, 1) => Some((Self::Home, year)),
            _ => None,
        }
    }
}
