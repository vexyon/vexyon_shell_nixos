//! vexyon-wallpapers — gives the person Vexyon's wallpapers, ONCE.
//!
//!     vexyon-wallpapers give DIR
//!
//! There is one picture per theme, drawn beforehand and shipped as an
//! ordinary image: vexyon-<theme>.jpg. This copies the ones of the installed
//! themes into the wallpaper folder, where they are like any other file.
//! What was given is written down (wallpapers-given), so a picture that is
//! deleted never comes back; a theme installed later brings its own.
//! Prints what it copied, one path per line.

use crate::util::*;

pub fn main(a: Vec<String>) -> i32 {
    let (Some("give"), Some(dir)) = (a.first().map(String::as_str), a.get(1).filter(|d| d.starts_with('/'))) else {
        eprintln!("usage: vexyon-wallpapers give DIR");
        return 2;
    };
    let data = format!("{}/.local/share/vexyon", home());
    let src = env("VEXYON_SHARE").map_or_else(|| format!("{data}/wallpapers"), |s| format!("{s}/wallpapers"));
    // what the old generator left (one PNG per theme and resolution)
    let _ = std::fs::remove_dir_all(p(&format!("{data}/wallpapers/generated")));

    let list = format!("{data}/wallpapers-given");
    let mut given: Vec<String> = read_text(&list).unwrap_or_default().lines().map(str::to_string).collect();
    let mut themes: Vec<String> =
        listdir(&format!("{data}/themes")).iter().filter_map(|f| f.strip_suffix(".json")).map(str::to_string).collect();
    themes.sort();
    let mut code = 0;
    let before = given.len();
    for t in themes {
        let name = format!("vexyon-{t}.jpg");
        let from = format!("{src}/{name}");
        if given.contains(&t) || !is_file(&from) {
            continue;
        }
        let to = join(dir, &name);
        if !lexists(&to) {
            let r = std::fs::read(p(&from)).and_then(|b| write_atomic(&to, &b, 0o644));
            if let Err(e) = r {
                eprintln!("vexyon-wallpapers: {to}: {}", strerror(&e));
                code = 1;
                continue; // tried again next time
            }
            let _ = put(&format!("{to}\n"));
        }
        given.push(t);
    }
    if given.len() != before {
        let _ = write_atomic(&list, &enc(&(given.join("\n") + "\n")), 0o644);
    }
    code
}
