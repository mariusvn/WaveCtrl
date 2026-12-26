//! What goes with a recording and is not in it: the position held, flight plans, the weather given to pilots, radio channels and
//! the commands already given. Read from `<recording>.exercise.ron`, beside the recording.

use crate::{Command, FlightPlan};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Exercise {
    pub title: String,
    /// Code of the sector of the controller (`chart::Sector`).
    pub position: String,
    /// Instead of the chart's: the sample counts from true north.
    pub variation_deg: Option<f64>,
    pub weather: Vec<Weather>,
    pub plans: Vec<FlightPlan>,
    pub commands: Vec<Command>,
    pub channels: Vec<Channel>,
    pub controllers: Vec<Controller>,
    pub messages: Vec<Message>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Weather {
    /// `chart::Airfield::name`.
    pub airfield: String,
    pub wind_from_deg: u16,
    pub wind_kt: u16,
    pub qnh_hpa: u16,
    /// Changed a moment ago: shown until the controller has read it.
    pub is_new: bool,
    /// Of the information given to pilots: "C". Empty: none.
    #[serde(default)]
    pub letter: String,
    /// "Closed until 10:30".
    #[serde(default)]
    pub note: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Channel {
    /// MHz, as written: "132.000".
    pub frequency: String,
    pub name: String,
    pub is_listening: bool,
    pub is_speaking: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Controller {
    pub position: String,
    pub frequency: String,
    /// "you" is the reader.
    pub person: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Message {
    pub time_s: f64,
    pub from: String,
    pub text: String,
}
