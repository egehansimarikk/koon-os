//! The weather of a place, from wttr.in.

use serde_json::Value;

use crate::icons::symbolic;
use crate::impulse::Options;
use crate::locale::text;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Weather {
    pub place: String,
    /// Of the World Weather Online codes.
    pub code: u32,
    /// With their units.
    pub temperature: String,
    pub feels_like: String,
    pub humidity: String,
    pub wind: String,
    pub uv: String,
    pub rain: String,
    pub pressure: String,
    pub visibility: String,
    pub sunrise: String,
    pub sunset: String,
}

impl Weather {
    pub fn icon(&self) -> &'static [u8] {
        match self.code {
            113 => symbolic::SUN,
            116 => symbolic::PARTLY_CLOUDY,
            119 | 122 => symbolic::CLOUD,
            143 | 248 | 260 => symbolic::FOG,
            200 | 386 | 389 | 392 | 395 => symbolic::STORM,
            179 | 182 | 185 | 227 | 230 | 281 | 284 | 311 | 314 | 317 | 320 | 323 | 326 | 329
            | 332 | 335 | 338 | 350 | 362 | 365 | 368 | 371 | 374 | 377 => symbolic::SNOW,
            0 => symbolic::CLOUD,
            _ => symbolic::RAIN,
        }
    }

    fn read(answer: &Value, us: bool) -> Option<Self> {
        let now = &answer["current_condition"][0];
        let field = |name: &str| now[name].as_str().unwrap_or("?").to_owned();
        let either = |metric: (&str, &str), imperial: (&str, &str)| {
            let (name, unit) = if us { imperial } else { metric };
            format!("{}{unit}", field(name))
        };
        let sky = &answer["weather"][0]["astronomy"][0];
        let sky = |name: &str| sky[name].as_str().unwrap_or("?").to_owned();
        let place = answer["nearest_area"][0]["areaName"][0]["value"].as_str();
        let wind = either(("windspeedKmph", " km/h"), ("windspeedMiles", " mph"));
        Some(Self {
            place: place.unwrap_or_default().into(),
            code: now["weatherCode"].as_str()?.parse().ok()?,
            temperature: either(("temp_C", "°C"), ("temp_F", "°F")),
            feels_like: either(("FeelsLikeC", "°C"), ("FeelsLikeF", "°F")),
            humidity: format!("{}%", field("humidity")),
            wind: format!("{} {wind}", field("winddir16Point")),
            uv: field("uvIndex"),
            rain: either(("precipMM", " mm"), ("precipInches", " in")),
            pressure: either(("pressure", " hPa"), ("pressureInches", " inHg")),
            visibility: either(("visibility", " km"), ("visibilityMiles", " mi")),
            sunrise: sky("sunrise"),
            sunset: sky("sunset"),
        })
    }
}

/// Asks for the weather. Blocks until it is there.
pub fn load(o: &Options) -> Result<Weather, String> {
    let city = o.text("bar.weather.city");
    if city.is_empty() && !o.enabled("bar.weather.enableGPS") {
        return Err(text(
            "Choose a city in the settings",
            "Ayarlardan bir şehir seçin",
        )
        .into());
    }
    // Without a city, it goes by the address of the computer.
    let url = format!(
        "https://wttr.in/{}?format=j1",
        crate::services::encode(city)
    );
    let answer = crate::services::get(o, &url, 512 * 1024)?;
    let answer = serde_json::from_str(&answer).map_err(|e| e.to_string())?;
    let mut weather = Weather::read(&answer, o.enabled("bar.weather.useUSCS"))
        .ok_or_else(|| "wttr.in: unknown answer".to_owned())?;
    if !city.is_empty() {
        weather.place = city.into();
    }
    Ok(weather)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_an_answer() {
        let answer = json!({
            "current_condition": [{
                "temp_C": "12", "temp_F": "54", "FeelsLikeC": "10", "FeelsLikeF": "50",
                "humidity": "71", "weatherCode": "116", "windspeedKmph": "9",
                "windspeedMiles": "6", "winddir16Point": "NW", "uvIndex": "2",
                "precipMM": "0.1", "pressure": "1018", "visibility": "10"
            }],
            "nearest_area": [{"areaName": [{"value": "Izmir"}]}],
            "weather": [{"astronomy": [{"sunrise": "08:20 AM", "sunset": "05:58 PM"}]}]
        });
        let weather = Weather::read(&answer, false).unwrap();
        assert_eq!(weather.temperature, "12°C");
        assert_eq!(weather.wind, "NW 9 km/h");
        assert_eq!(weather.place, "Izmir");
        assert_eq!(weather.icon(), symbolic::PARTLY_CLOUDY);
        assert_eq!(Weather::read(&answer, true).unwrap().temperature, "54°F");
        assert!(Weather::read(&json!({}), false).is_none());
    }
}
