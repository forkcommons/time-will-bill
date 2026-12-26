//! Prints the holidays of `data/holidays.json` as `D|country|region|date|name` lines, for
//! `C:\dev\time-and-billing-notes\helpers\check_holidays.py`.

use twb_core::Date;

fn main() {
    let start = Date::parse("2020-01-01").expect("date");
    let end = Date::parse("2035-12-31").expect("date");
    let countries = twb_timeoff::holidays::countries().expect("holidays");
    for country in countries {
        for h in twb_timeoff::holidays::occurrences(&country.code, None, start, end).expect("occ") {
            println!("D|{}||{}|{}", country.code, h.date, h.name);
        }
        for region in &country.regions {
            for h in
                twb_timeoff::holidays::occurrences(&country.code, Some(&region.code), start, end)
                    .expect("occ")
            {
                println!("D|{}|{}|{}|{}", country.code, region.code, h.date, h.name);
            }
        }
    }
}
