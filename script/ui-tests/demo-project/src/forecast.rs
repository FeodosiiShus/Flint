/// The weather of one day.
pub struct Forecast {
    pub day: u32,
    pub degrees: i32,
    pub is_raining: bool,
}

impl Forecast {
    /// The same day always has the same weather.
    pub fn for_day(day: u32) -> Self {
        Self {
            day,
            degrees: 12 + (day as i32 * 7) % 15,
            is_raining: day % 3 == 1,
        }
    }

    pub fn describe(&self) -> String {
        let sky = if self.is_raining { "rain" } else { "sun" };
        format!("Day {}: {} degrees, {sky}", self.day, self.degrees)
    }
}
