//! The native mods compiled into this build of the game. A UWP app cannot load a mod library,
//! so the port's CI build compiles the player's chosen registry mods in (`xbox/native-gen`),
//! and ships each mod's package in `horizon-native-mods/` beside the executable, where the game
//! reads it again as it starts.
mod list;

pub use list::{BUILT, entries};
