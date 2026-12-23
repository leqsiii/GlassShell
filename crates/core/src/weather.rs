//! Kinds of weather shared by the client (`win_shell`) and the icons (`gfx`).

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WeatherIconKind {
    ClearDay,
    ClearNight,
    PartlyCloudy,
    Cloudy,
    Fog,
    Rain,
    Snow,
    Storm,
}
