//! A rolling month of local solar time. Querying the simulation is read-only.
use super::{Conditions, GameSession, LocalWeather, Sky, WeatherMode};
use voxorb_core::orbits::solar_day_period;

pub const DAYS: usize = 30;
pub const PER_HOUR: usize = 6;
pub const PER_DAY: usize = 24 * PER_HOUR;
pub const MINUTES: usize = 60 / PER_HOUR;

pub struct Forecast {
    pub samples: Vec<Conditions>,
    pub summary: [Sky; DAYS],
    pub start_minute: usize,
    issued: f64,
    day_length: f64,
    site: (i32, i32, i32, WeatherMode),
}

fn site(s: &GameSession) -> (i32, i32, i32, WeatherMode) {
    (
        s.current_body.seed,
        s.player.x.floor() as i32,
        s.player.z.floor() as i32,
        s.weather_mode,
    )
}

fn minute(s: &GameSession) -> usize {
    let (h, m) = s.local_time();
    (h * 60 + m) as usize
}

impl Forecast {
    pub fn new(s: &GameSession) -> Self {
        let local = LocalWeather::new(s);
        let day_length = solar_day_period(&s.current_system, &s.current_body);
        // Include the endpoint for inspecting the exact +30 day forecast.
        let samples: Vec<_> = (0..=DAYS * PER_DAY)
            .map(|i| local.at(s.simulation_seconds + i as f64 * day_length / PER_DAY as f64))
            .collect();
        let summary =
            std::array::from_fn(|day| outlook(&samples[day * PER_DAY..(day + 1) * PER_DAY]));
        Self {
            samples,
            summary,
            start_minute: minute(s),
            issued: s.simulation_seconds,
            day_length,
            site: site(s),
        }
    }

    pub fn current(&self, s: &GameSession) -> bool {
        self.site == site(s)
            && self.start_minute == minute(s)
            && (0.0..self.day_length / 1440.).contains(&(s.simulation_seconds - self.issued))
    }

    pub fn clock(&self, index: usize) -> String {
        let t = self.start_minute + index * MINUTES;
        format!("{:02}:{:02}", t / 60 % 24, t % 60)
    }

    pub fn local_date(&self, index: usize) -> String {
        let day = (self.start_minute + index * MINUTES) / 1440;
        let clock = self.clock(index);
        match day {
            0 => format!("今天 {clock}"),
            1 => format!("明天 {clock}"),
            _ => format!("{day} 天后 {clock}"),
        }
    }

    pub fn day(&self, day: usize) -> &[Conditions] {
        &self.samples[day * PER_DAY..(day + 1) * PER_DAY]
    }

    pub fn precipitation_change(&self) -> Option<usize> {
        let wet = self.samples[0].sky().wet();
        self.samples.iter().position(|c| c.sky().wet() != wet)
    }
}

// Give passing cyclones priority even if it already rained earlier in the day.
fn outlook(samples: &[Conditions]) -> Sky {
    let mut counts = [0; 8];
    let mut best = Sky::Clear;
    let severity = |sky| match sky {
        Sky::TropicalCyclone | Sky::TemperateCyclone => 4,
        Sky::Downpour => 3,
        Sky::Storm | Sky::Snow => 2,
        Sky::Rain => 1,
        _ => 0,
    };
    for sample in samples {
        let sky = sample.sky();
        if severity(sky) > severity(best) {
            best = sky;
        } else if !best.wet() {
            counts[sky as usize] += 1;
            if counts[sky as usize] > counts[best as usize] {
                best = sky;
            }
        }
    }
    best
}

// The small display only needs four samples, even while travelling.
pub fn glance(s: &GameSession) -> [Sky; 4] {
    let local = LocalWeather::new(s);
    let day = solar_day_period(&s.current_system, &s.current_body);
    [0., 6., 12., 18.].map(|h| local.at(s.simulation_seconds + h * day / 24.).sky())
}
