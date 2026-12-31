//! Lists, completes and reopens KakaoTalk Talk Calendar tasks.

pub mod api;
#[cfg(windows)]
pub mod browser;
mod callback;
pub mod change_log;
pub mod cli;
pub mod credentials;
#[cfg(windows)]
pub mod dpapi;
pub mod error;
mod http;
pub mod login;
pub mod service;
pub mod task;
pub mod tokens;
