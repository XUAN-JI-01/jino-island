// Existing V3.0.5 compatibility cases. See LICENSE for attribution.
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wheels_wrap_time_and_cross_months_without_invalid_dates(){
        let mut picker=ReminderPicker::new(Some("2028-02-28 23:59"));
        picker.adjust(0,1);picker.adjust(1,1);picker.adjust(2,1);
        assert_eq!(picker.due(),"2028-02-29 00:00");
        picker.adjust(0,1);assert_eq!(picker.due(),"2028-03-01 00:00");
        picker.adjust(1,-1);picker.adjust(2,-1);assert_eq!(picker.due(),"2028-03-01 23:59");
    }
    #[test]
    fn date_wheel_stops_at_today_and_ignores_date_overflow(){
        let mut picker=ReminderPicker::new(None);picker.adjust(0,-10000);
        assert_eq!(picker.selected().date(),Local::now().date_naive());
        let due=picker.due();picker.adjust(0,i64::MAX);assert_eq!(picker.due(),due);
        assert_eq!(picker.label(0,picker.positions[0]),"今天");
    }
}
