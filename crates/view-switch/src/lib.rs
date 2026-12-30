//! # view-switch
//!
//! The **My Workspace / Admin** toggle that sits at the top of the sidebar, replacing an
//! "Admin" block at the bottom of the menu.
//!
//! * Two menus, one per view. Admin items never show in My Workspace and the other way round.
//! * The server decides who may use Admin. A cookie that says `admin` from someone who isn't
//!   an admin is ignored, and admin paths are refused for them.
//! * The choice is remembered (cookie, plus your own store if you want it per user).
//! * Opening an admin link directly switches the view to Admin, so deep links work.
//! * Analytics is the home screen of both views. Admin home is the company-wide dashboard.
//! * A small JS widget (`assets/view-switch.js` + `.css`) draws the toggle and the grouped,
//!   collapsible menu from `GET {base}/nav`. React apps can use the JSON directly.
//!
//! Build with exactly one of the features `axum07` or `axum08`, matching the host app.

#[cfg(all(feature = "axum07", feature = "axum08"))]
compile_error!("view-switch: enable only one of the features `axum07` or `axum08`");
#[cfg(not(any(feature = "axum07", feature = "axum08")))]
compile_error!("view-switch: enable the feature `axum07` or `axum08` to match your app's axum version");

#[cfg(feature = "axum07")]
/// The axum this crate was built against (re-exported so tests and examples match).
pub use axum07 as axum;
#[cfg(feature = "axum08")]
pub use axum08 as axum;

pub mod host;
pub mod mode;
pub mod nav;
pub mod routes;

pub use host::{ViewHost, Viewer};
pub use mode::Mode;
pub use nav::{Group, Item, NavError, NavSet};
pub use routes::{guard, router, Config, ViewSwitch};

/// The widget's script, served at `{base}/assets/view-switch.js`.
pub const WIDGET_JS: &str = include_str!("../assets/view-switch.js");
/// The widget's styles, served at `{base}/assets/view-switch.css`.
pub const WIDGET_CSS: &str = include_str!("../assets/view-switch.css");
