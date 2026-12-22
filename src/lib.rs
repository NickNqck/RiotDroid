//! RiotDroid : lanceur qui pilote l'émulateur Android officiel pour afficher Riot Mobile.

pub mod account_ops;
pub mod accounts;
pub mod apk;
pub mod app;
pub mod avd;
pub mod camera;
pub mod camera_install;
pub mod config;
pub mod doctor;
pub mod download;
pub mod emulator;
pub mod flow;
pub mod grpc;
pub mod input;
pub mod instance;
pub mod menu;
pub mod runner;
pub mod sdk;
pub mod setup;
pub mod shortcut;
pub mod switch;
pub mod title;
pub mod users;
pub mod window;
pub use flow::run_all;
