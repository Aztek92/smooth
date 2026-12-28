//! The phone that belongs to this computer: what the card says that Phone Link writes for the Start menu of
//! Windows, and what Bluetooth knows.
use serde_json::Value;

/// Phone Link itself, the way Windows names it in its list of apps.
pub const APP: &str = "Microsoft.YourPhone_8wekyb3d8bbwe!App";
const SCHEME: &str = "ms-phone:";
/// Where all the notifications of the phone are.
pub const NOTES: &str = "ms-phone:phonenotifications";
const PACKAGES: [&str; 2] = ["Microsoft.YourPhone_", "MicrosoftWindows.CrossDevice_"];

/// Whether a notification was handed on from the phone.
pub fn sent(aumid: &str) -> bool {
    PACKAGES.iter().any(|p| aumid.starts_with(p))
}

/// Something that happened on the phone, in the words of Phone Link.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Event {
    pub title: String,
    pub when: String,
    pub link: String,
    /// A small picture, as it would be in a file.
    pub picture: Option<Vec<u8>>,
}
/// Something Phone Link can do.
#[derive(Clone, Debug, PartialEq)]
pub struct Feature {
    pub kind: Kind,
    pub name: String,
    pub link: String,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Screen,
    Messages,
    Calls,
    Photos,
    Files,
}
impl Kind {
    pub fn of(link: &str) -> Option<Kind> {
        let what = link.strip_prefix(SCHEME)?.trim_start_matches('/');
        Some(match what.split(['?', '/']).next()? {
            "remoting" => Kind::Screen,
            "messages" => Kind::Messages,
            "calling" => Kind::Calls,
            "photos" => Kind::Photos,
            "filetransfer" => Kind::Files,
            _ => return None,
        })
    }
}

/// What Phone Link would show beside Start.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Card {
    pub name: String,
    pub battery: Option<u8>,
    /// Whether it is connected, in words.
    pub state: String,
    pub features: Vec<Feature>,
    pub events: Vec<Event>,
}
/// A phone paired over Bluetooth.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Paired {
    pub name: String,
    pub connected: bool,
    pub battery: Option<u8>,
}
/// Both together.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Phone {
    /// Empty if there is none.
    pub name: String,
    pub connected: bool,
    pub battery: Option<u8>,
    pub state: String,
    pub features: Vec<Feature>,
    pub events: Vec<Event>,
}
impl Phone {
    pub fn new(card: Option<Card>, paired: &[Paired]) -> Phone {
        let card = card.unwrap_or_default();
        // Without Phone Link, the one that is here now.
        let own = if card.name.is_empty() { paired.iter().max_by_key(|p| p.connected) } else { paired.iter().find(|p| p.name == card.name) };
        let near = own.is_some_and(|p| p.connected);
        Phone {
            connected: card.battery.is_some() || near,
            battery: card.battery.or(own.filter(|p| p.connected).and_then(|p| p.battery)),
            name: if card.name.is_empty() { own.map(|p| p.name.clone()).unwrap_or_default() } else { card.name },
            state: card.state,
            features: card.features,
            events: card.events,
        }
    }
    pub fn feature(&self, k: Kind) -> Option<&Feature> {
        self.features.iter().find(|f| f.kind == k)
    }
}

/// Without the number each card gets for the records of Microsoft. With it, every card would look like news.
fn plain(link: &str) -> String {
    let Some((to, query)) = link.split_once('?') else { return link.into() };
    let rest: Vec<_> = query.split('&').filter(|q| !q.starts_with("cid=")).collect();
    format!("{to}?{}", rest.join("&"))
}
/// Read the card. It is made for being looked at, so everything is found by its shape and by where it leads, never
/// by its words, which are in the language of Windows. `None` when it is about no phone.
pub fn card(json: &str) -> Option<Card> {
    let v: Value = serde_json::from_str(json).ok()?;
    let mut c = Card { name: v["body"].as_array()?.iter().find(|b| b["type"] == "TextBlock").and_then(|b| text(b, "text"))?, ..Default::default() };
    // Above the list are signs, explained in words. The first is about the connection, and while there is one, another
    // has the battery level.
    let mut signs = vec![];
    for b in v["body"].as_array()?.iter().filter(|b| b["customStyle"] != "scroll") {
        explained(b, &mut signs);
    }
    // What follows the first sentence is advice.
    c.state = signs.first().and_then(|t| t.split(". ").next()).unwrap_or_default().to_string();
    c.battery = signs.iter().find_map(|t| percent(t));
    let mut parts = vec![];
    collect(&v["body"], &mut parts);
    for p in parts {
        let link = p["selectAction"]["url"].as_str().unwrap_or_default();
        let mut words = vec![];
        texts(p, &mut words);
        if let ([title, when, ..], true) = (&words[..], link.starts_with(SCHEME)) {
            c.events.push(Event { title: title.clone(), when: when.clone(), link: plain(link), picture: picture(p) });
        } else if let ([name], Some(kind)) = (&words[..], Kind::of(link)) {
            c.features.push(Feature { kind, name: name.clone(), link: plain(link) });
        }
    }
    for a in v["companionActions"].as_array().into_iter().flatten() {
        let link = a["url"].as_str().unwrap_or_default();
        if let (Some(kind @ Kind::Screen), Some(name)) = (Kind::of(link), text(a, "title")) {
            c.features.insert(0, Feature { kind, name, link: plain(link) });
        }
    }
    Some(c)
}
fn text(v: &Value, key: &str) -> Option<String> {
    v[key].as_str().map(str::trim).filter(|t| !t.is_empty()).map(str::to_string)
}
/// The words that belong to pictures.
fn explained(v: &Value, out: &mut Vec<String>) {
    if v["type"] == "Image" {
        out.extend(text(v, "tooltip"));
    }
    children(v, &mut |c| explained(c, out));
}
/// Everything that leads somewhere.
fn collect<'a>(v: &'a Value, out: &mut Vec<&'a Value>) {
    if v["selectAction"].is_object() {
        out.push(v);
    }
    children(v, &mut |c| collect(c, out));
}
fn texts(v: &Value, out: &mut Vec<String>) {
    if v["type"] == "TextBlock" {
        out.extend(text(v, "text"));
    }
    children(v, &mut |c| texts(c, out));
}
fn picture(v: &Value) -> Option<Vec<u8>> {
    if v["type"] == "Image" {
        return base64(v["url"].as_str()?.strip_prefix("data:")?.split_once(";base64,")?.1);
    }
    let mut found = None;
    children(v, &mut |c| {
        if found.is_none() {
            found = picture(c);
        }
    });
    found
}
fn children<'a>(v: &'a Value, each: &mut dyn FnMut(&'a Value)) {
    if let Some(list) = v.as_array() {
        list.iter().for_each(&mut *each);
    }
    for key in ["items", "columns"] {
        v[key].as_array().into_iter().flatten().for_each(&mut *each);
    }
}
/// The number beside a percent sign. Some languages write the sign first.
fn percent(s: &str) -> Option<u8> {
    let at = s.find(['%', '٪'])?;
    let (before, after) = s.split_at(at);
    let digits = |c: &char| c.is_ascii_digit();
    let front: String = before.trim_end().chars().rev().take_while(digits).collect::<Vec<_>>().into_iter().rev().collect();
    let back: String = after.chars().skip(1).skip_while(|c| c.is_whitespace()).take_while(digits).collect();
    let n = if front.is_empty() { back } else { front };
    n.parse().ok().filter(|n| *n <= 100)
}
fn base64(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() / 4 * 3);
    let (mut bits, mut n) = (0u32, 0);
    for b in s.trim_end_matches('=').bytes() {
        let v = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        bits = bits << 6 | v as u32;
        n += 6;
        if n >= 8 {
            n -= 8;
            out.push((bits >> n) as u8);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Shaped like the real one, with a phone and words of our own.
    fn example(battery: &str) -> String {
        use serde_json::json;
        // The signs lead somewhere only while something is wrong.
        let sign = |words: &str| match percent(words) {
            Some(_) => json!({"type": "Column", "items": [{"type": "Image", "url": "data:x", "tooltip": words}]}),
            None => json!({"type": "Column", "items": [{"type": "Image", "url": "data:x", "tooltip": words}], "selectAction": {"title": words, "url": "ms-phone:?indicator"}}),
        };
        let row = |link: &str, words: &[&str]| {
            let words: Vec<_> = words.iter().map(|w| json!({"type": "TextBlock", "text": w})).collect();
            let picture = json!({"type": "Image", "url": "data:image/png;base64,QUJD", "tooltip": "Now 50% off"});
            json!({"type": "ColumnSet", "columns": [{"type": "Column", "items": [picture]}, {"type": "Column", "items": words}], "selectAction": {"title": "x", "url": link}})
        };
        json!({
            "body": [
                {"type": "ColumnSet", "tooltip": "Screen", "columns": [{"type": "Column", "items": [{"type": "Image", "url": "data:x"}], "selectAction": {"title": "Screen", "url": "ms-phone:remoting?a=1"}}]},
                {"type": "TextBlock", "text": "Pocket 5"},
                {"type": "ColumnSet", "columns": [sign("Connected to your PC. Open Phone Link"), sign(battery)]},
                {"type": "Container", "customStyle": "scroll", "items": [
                    row("ms-phone:messages?a", &["Messages"]),
                    row("ms-phone:filetransfer?a", &["Send files"]),
                    row("https://example.com/", &["Elsewhere"]),
                    row("ms-phone:photos?mediaid=1&cid=9a-b&ref=x", &["New photo", "Today at 14:25"]),
                ]},
            ],
            "companionActions": [{"title": "Open Phone Link", "url": "ms-phone:?a"}, {"title": "Open phone screen", "url": "ms-phone:remoting?b=2"}],
        })
        .to_string()
    }
    #[test]
    fn reads_the_card() {
        let c = card(&example("Battery 80% remaining, charging")).unwrap();
        assert_eq!((c.name.as_str(), c.battery, c.state.as_str()), ("Pocket 5", Some(80), "Connected to your PC"));
        assert_eq!(c.features.iter().map(|f| (f.kind, f.name.as_str())).collect::<Vec<_>>(), [(Kind::Screen, "Open phone screen"), (Kind::Messages, "Messages"), (Kind::Files, "Send files")]);
        assert_eq!(c.events, [Event { title: "New photo".into(), when: "Today at 14:25".into(), link: "ms-phone:photos?mediaid=1&ref=x".into(), picture: Some(b"ABC".to_vec()) }]);
        assert_eq!(card(&example("Battery is not available")).unwrap().battery, None);
        for x in ["", "{}", "[]", "null", r#"{"body":[]}"#, r#"{"body":[{"type":"TextBlock"}]}"#, r#"{"body":{"type":"TextBlock","text":"a"}}"#] {
            assert_eq!(card(x), None, "{x}");
        }
    }
    #[test]
    fn a_percentage_in_any_language() {
        for (s, n) in [("Bateria: 7%", Some(7)), ("Noch 100\u{a0}% übrig", Some(100)), ("Pil %45", Some(45)), ("剩余 63%。", Some(63)), ("%", None), ("300%", None), ("5 h", None), ("", None)] {
            assert_eq!(percent(s), n, "{s}");
        }
    }
    #[test]
    fn decodes_pictures() {
        for (s, b) in [("", &b""[..]), ("QQ==", b"A"), ("QUI=", b"AB"), ("+/+/", &[0xfb, 0xff, 0xbf])] {
            assert_eq!(base64(s).as_deref(), Some(b));
        }
        assert_eq!(base64("a b"), None);
    }
    #[test]
    fn bluetooth_fills_the_gaps() {
        let p = |name: &str, connected, battery| Paired { name: name.into(), connected, battery };
        let near = [p("Old one", false, Some(3)), p("Pocket 5", true, Some(70))];
        let cut = || card(&example("no idea"));
        let is = |x: Phone| (x.name, x.connected, x.battery);
        assert_eq!(is(Phone::new(card(&example("80%")), &near)), ("Pocket 5".into(), true, Some(80)));
        assert_eq!(is(Phone::new(cut(), &near)), ("Pocket 5".into(), true, Some(70)));
        // Another phone says nothing about this one, and neither does a level from before.
        assert_eq!(is(Phone::new(cut(), &near[..1])), ("Pocket 5".into(), false, None));
        assert_eq!(is(Phone::new(cut(), &[p("Pocket 5", false, Some(70))])), ("Pocket 5".into(), false, None));
        assert_eq!(is(Phone::new(None, &near)), ("Pocket 5".into(), true, Some(70)));
        assert_eq!(Phone::new(None, &[]), Phone::default());
    }
    #[test]
    fn knows_its_notifications() {
        assert!(sent("Microsoft.YourPhone_8wekyb3d8bbwe!YourPhoneNotifications_com.example.chat"));
        assert!(sent("MicrosoftWindows.CrossDevice_cw5n1h2txyewy!App"));
        assert!(!sent("Microsoft.YourPhoneBook!App") && !sent(""));
    }
}
