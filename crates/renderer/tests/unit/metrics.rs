use super::{TrackingMode, tracking_mode};

#[test]
fn windowed_release_uses_summary_and_headless_release_stays_opt_in() {
	assert_eq!(
		tracking_mode(true, false, Some("regular"), None),
		Ok(TrackingMode::Summary)
	);
	assert_eq!(
		tracking_mode(false, false, Some("regular"), None),
		Ok(TrackingMode::Disabled)
	);
}

#[test]
fn debug_mode_uses_inventory_and_explicit_settings_take_precedence() {
	assert_eq!(
		tracking_mode(false, true, None, None),
		Ok(TrackingMode::Inventory)
	);
	assert_eq!(
		tracking_mode(true, false, Some("debug"), None),
		Ok(TrackingMode::Inventory)
	);
	assert_eq!(
		tracking_mode(true, true, Some("debug"), Some("0")),
		Ok(TrackingMode::Disabled)
	);
	assert_eq!(
		tracking_mode(false, false, None, Some("1")),
		Ok(TrackingMode::Inventory)
	);
	assert!(tracking_mode(true, true, None, Some("typo")).is_err());
}
