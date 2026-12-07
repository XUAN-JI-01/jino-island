use super::*;
#[test]
fn menu_flags_and_activation_round_trip_without_a_window() {
    for bits in 0..8 {
        assert_eq!(State::decode(bits).bits(), bits);
    }
    assert_eq!(window::command(Event::OpenSettings), Some(WM_APP + 4));
    assert_eq!(window::command(Event::OpenCalendar), Some(WM_APP + 5));
    assert_eq!(window::command(Event::OpenAbout), Some(WM_APP + 6));
    assert_eq!(window::command(Event::OpenAppearance), Some(WM_APP + 7));
    assert!(window::command(Event::ToggleAutostart).is_none());
}
#[test]
fn startup_is_quoted_and_labels_do_not_leave_half_a_surrogate() {
    let path = std::ffi::OsStr::new(r"C:\Program Files\Jino\island.exe");
    let value = startup::startup_command(path);
    assert_eq!(
        String::from_utf16(&value).unwrap(),
        "\"C:\\Program Files\\Jino\\island.exe\"\0"
    );
    let mut title = [0; 3];
    icon::copy_label(&mut title, "测🌊");
    assert_eq!(title, ['测' as u16, 0, 0]);
}
