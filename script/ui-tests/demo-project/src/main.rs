mod forecast;

use forecast::Forecast;

fn main() {
    for day in 0..3 {
        println!("{}", Forecast::for_day(day).describe());
    }
}
