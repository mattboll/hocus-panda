//! The still drawings cut into the rig's parts (#946 pass 2): nothing
//! drawn changes, each element of `assets/*.svg` is only sorted into the
//! part it moves with (feet, body, arms, head, ears, face, bow, hat,
//! props), kept as written. What differs between moods (the face, the
//! props, where the arms and the hat are, the magic ear) is kept per mood,
//! as numbers read from the drawing where the rig moves it.
//!
//! The drawings are this crate's own, written one element a line in a
//! fixed order: a small reader of that SVG is enough, no XML library.

/// An element of a drawing: its tag, its opening tag's attributes, its
/// whole text, and what it holds.
#[derive(Debug, Clone)]
pub(crate) struct El<'a> {
    pub tag: &'a str,
    head: &'a str,
    pub raw: &'a str,
    pub kids: Vec<El<'a>>,
}

impl<'a> El<'a> {
    pub fn attr(&self, name: &str) -> Option<&'a str> {
        let key = format!(" {name}=\"");
        let start = self.head.find(&key)? + key.len();
        let len = self.head[start..].find('"')?;
        Some(&self.head[start..start + len])
    }

    fn num(&self, name: &str) -> f32 {
        self.attr(name)
            .and_then(|v| v.parse().ok())
            .unwrap_or_default()
    }

    /// What it holds, as written.
    pub fn inner(&self) -> String {
        self.kids.iter().map(|k| k.raw).collect::<Vec<_>>().join("")
    }

    fn walk(&self) -> Vec<&El<'a>> {
        let mut all = vec![self];
        for kid in &self.kids {
            all.extend(kid.walk());
        }
        all
    }

    fn d_starts(&self, prefix: &str) -> bool {
        self.tag == "path" && self.attr("d").is_some_and(|d| d.starts_with(prefix))
    }

    fn holds(&self, what: impl Fn(&El) -> bool) -> bool {
        self.walk().into_iter().any(what)
    }

    /// The height it starts at: its centre's, a path's first point's, or
    /// its first element's.
    fn y(&self) -> f32 {
        match self.tag {
            "circle" | "ellipse" => self.num("cy"),
            "path" => self
                .attr("d")
                .and_then(|d| numbers(d).get(1).copied())
                .unwrap_or_default(),
            _ => self.kids.first().map_or(0.0, El::y),
        }
    }

    /// An ellipse's centre, radii and turn (degrees).
    fn ellipse(&self) -> [f32; 5] {
        let turn = self
            .attr("transform")
            .and_then(|t| t.strip_prefix("rotate("))
            .and_then(|t| numbers(t).first().copied())
            .unwrap_or_default();
        [
            self.num("cx"),
            self.num("cy"),
            self.num("rx"),
            self.num("ry"),
            turn,
        ]
    }
}

/// The numbers in `s`, in order.
pub(crate) fn numbers(s: &str) -> Vec<f32> {
    s.split(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-'))
        .filter(|w| !w.is_empty())
        .filter_map(|w| w.parse().ok())
        .collect()
}

/// The elements in `s` from `at`, up to their parent's closing tag (or the
/// end): with where they stop.
fn read(s: &str, mut at: usize) -> (Vec<El<'_>>, usize) {
    let mut els = Vec::new();
    loop {
        at += s[at..].len() - s[at..].trim_start().len();
        let rest = &s[at..];
        if rest.is_empty() || rest.starts_with("</") {
            return (els, at);
        }
        if rest.starts_with("<!--") {
            at += rest.find("-->").map_or(rest.len(), |e| e + 3);
            continue;
        }
        let Some(close) = rest.find('>') else {
            return (els, s.len());
        };
        let name_end = rest[1..]
            .find(|c: char| c.is_whitespace() || c == '>' || c == '/')
            .map_or(close, |e| e + 1);
        let tag = &rest[1..name_end];
        let head = &rest[name_end..close];
        let start = at;
        if head.ends_with('/') {
            at += close + 1;
            els.push(El {
                tag,
                head,
                raw: &s[start..at],
                kids: Vec::new(),
            });
            continue;
        }
        let (kids, end) = read(s, at + close + 1);
        let end_tag = format!("</{tag}>");
        at = if s[end..].starts_with(&end_tag) {
            end + end_tag.len()
        } else {
            end
        };
        els.push(El {
            tag,
            head,
            raw: &s[start..at],
            kids,
        });
    }
}

/// A drawing's view box, and the elements its `<svg>` holds.
fn drawing(src: &str) -> ([f32; 4], Vec<El<'_>>) {
    let Some(svg) = src.find("<svg") else {
        return ([0.0; 4], Vec::new());
    };
    let open = src[svg..].find('>').map_or(src.len(), |e| svg + e + 1);
    let root = El {
        tag: "svg",
        head: &src[svg + 4..open - 1],
        raw: "",
        kids: Vec::new(),
    };
    let view = root.attr("viewBox").map(numbers).unwrap_or_default();
    let view = [0, 1, 2, 3].map(|i| view.get(i).copied().unwrap_or_default());
    (view, read(src, open).0)
}

/// Where an arm is drawn: behind the head, between the bow and the hat,
/// or in front of everything.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Layer {
    Back,
    Mid,
    Front,
}

/// The magic ear's look in a mood: its colour, its rim, where it turns.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Ear {
    pub fill: String,
    pub stroke: String,
    pub width: String,
    /// `translate(x y) rotate(turn 85 33)`.
    pub t: [f32; 3],
}

/// One mood's drawing cut into the rig's parts.
#[derive(Debug, Clone)]
pub(crate) struct Cut {
    pub view: [f32; 4],
    /// The parts every mood shares, as written.
    pub ear_l: String,
    pub foot_l: String,
    pub foot_r: String,
    pub body: String,
    pub head: String,
    pub patch_l: String,
    pub patch_r: String,
    pub nose: String,
    pub ear: Ear,
    /// The face: its eyes (which blink), the rest (mouth, glasses).
    pub eyes: Vec<String>,
    pub mouth: Vec<String>,
    /// Props behind the arms (the laptop, the clipboard), and behind
    /// the secretary's ear (her pencil).
    pub torso_back: Vec<String>,
    pub head_back: Vec<String>,
    /// Props in front: moving with the head, with the right arm, or not.
    pub with_head: Vec<String>,
    pub with_arm: Vec<String>,
    pub world: Vec<String>,
    /// Each arm's ellipse (centre, radii, turn), its layer, and how arms
    /// are drawn.
    pub arms: [[f32; 5]; 2],
    pub layers: [Layer; 2],
    pub arm_style: String,
    /// The hat: where it is (x, y, turn), and its drawing.
    pub hat: Option<[f32; 3]>,
    pub hat_inner: String,
    pub bow: Option<String>,
    /// The secretary's clipboard's dot's colour.
    pub dot: Option<String>,
}

const STYLE: [&str; 4] = ["fill", "stroke", "stroke-width", "paint-order"];

fn style(el: &El) -> String {
    STYLE
        .iter()
        .filter_map(|k| el.attr(k).map(|v| format!(" {k}=\"{v}\"")))
        .collect()
}

/// `src` (a still drawing) cut into the rig's parts.
pub(crate) fn cut(src: &str) -> Cut {
    let (view, mut els) = drawing(src);
    // Resting: one breathing group round it all.
    if els.len() == 1
        && els.first().is_some_and(|e| e.attr("id") == Some("body"))
        && let Some(body) = els.pop()
    {
        els = body.kids;
    }
    let mut c = Cut {
        view,
        ear_l: String::new(),
        foot_l: String::new(),
        foot_r: String::new(),
        body: String::new(),
        head: String::new(),
        patch_l: String::new(),
        patch_r: String::new(),
        nose: String::new(),
        ear: Ear {
            fill: String::new(),
            stroke: String::new(),
            width: String::new(),
            t: [0.0; 3],
        },
        eyes: Vec::new(),
        mouth: Vec::new(),
        torso_back: Vec::new(),
        head_back: Vec::new(),
        with_head: Vec::new(),
        with_arm: Vec::new(),
        world: Vec::new(),
        arms: [[0.0; 5]; 2],
        layers: [Layer::Back; 2],
        arm_style: String::new(),
        hat: None,
        hat_inner: String::new(),
        bow: None,
        dot: None,
    };
    let (mut seen_head, mut seen_patch, mut after_face) = (false, false, false);
    let mut raised = None;
    let mut face = Vec::new();
    for el in &els {
        let is = |cx: &str, cy: &str| el.attr("cx") == Some(cx) && el.attr("cy") == Some(cy);
        if el.tag == "circle" && is("37", "31") {
            c.ear_l = el.raw.to_owned();
        } else if el.tag == "ellipse" && is("85", "33") {
            let t = el.attr("transform").unwrap_or_default();
            let moved = t
                .find("translate(")
                .map(|i| numbers(&t[i + 10..]))
                .unwrap_or_default();
            let turn = t
                .find("rotate(")
                .and_then(|i| numbers(&t[i + 7..]).first().copied())
                .unwrap_or_default();
            c.ear = Ear {
                fill: el.attr("fill").unwrap_or_default().to_owned(),
                stroke: el.attr("stroke").unwrap_or_default().to_owned(),
                width: el.attr("stroke-width").unwrap_or_default().to_owned(),
                t: [
                    moved.first().copied().unwrap_or_default(),
                    moved.get(1).copied().unwrap_or_default(),
                    turn,
                ],
            };
        } else if el.tag == "ellipse" && el.attr("cy") == Some("108") {
            if el.attr("cx") == Some("45") {
                c.foot_l = el.raw.to_owned();
            } else {
                c.foot_r = el.raw.to_owned();
            }
        } else if el.tag == "ellipse" && is("60", "91") {
            c.body = el.raw.to_owned();
        } else if el.tag == "ellipse" && is("60", "54") {
            c.head = el.raw.to_owned();
            seen_head = true;
        } else if el.d_starts("M39 47") {
            c.patch_l = el.raw.to_owned();
        } else if el.d_starts("M81 47") {
            c.patch_r = el.raw.to_owned();
            seen_patch = true;
        } else if el.d_starts("M56.5 62.4") {
            c.nose = el.raw.to_owned();
        } else if el.tag == "g" && el.attr("id") == Some("swing") {
            raised = el.kids.iter().find(|k| k.tag == "ellipse").map(El::ellipse);
            if let Some(placed) = el.kids.iter().find(|k| k.tag == "g") {
                let n = numbers(placed.attr("transform").unwrap_or_default());
                c.hat = Some([0, 1, 2].map(|i| n.get(i).copied().unwrap_or_default()));
                c.hat_inner = placed.kids.first().map(El::inner).unwrap_or_default();
            }
            after_face = true;
        } else if el.tag == "g" && el.holds(|x| x.d_starts("M60 83") || x.d_starts("M60 80")) {
            c.bow = Some(el.raw.to_owned());
            after_face = true;
        } else if el.tag == "g" && matches!(el.attr("id"), Some("paw-l" | "paw-r")) {
            if let Some(paw) = el.kids.iter().find(|k| k.tag == "ellipse") {
                let [left, right] = &mut c.arms;
                *if el.attr("id") == Some("paw-r") {
                    right
                } else {
                    left
                } = paw.ellipse();
                c.arm_style = style(paw);
            }
        } else if el.tag == "g"
            && el.attr("fill") == Some("#23262E")
            && let [left, right] = el.kids.as_slice()
            && left.tag == "ellipse"
            && right.tag == "ellipse"
        {
            c.arms = [left.ellipse(), right.ellipse()];
            c.arm_style = style(el);
            let layer = if after_face {
                Layer::Front
            } else {
                Layer::Back
            };
            c.layers = [layer; 2];
        } else if !seen_head {
            if c.ear_l.is_empty() {
                // The secretary's pencil, behind her ear.
                c.head_back.push(el.raw.to_owned());
            } else {
                if el.tag == "circle" {
                    c.dot = el.attr("fill").map(str::to_owned);
                }
                c.torso_back.push(el.raw.to_owned());
            }
        } else if seen_patch && !after_face {
            face.push(el);
        } else {
            let ids = ["ring1", "ring2", "ask", "z1", "z2"];
            if el.holds(|x| x.attr("id").is_some_and(|id| ids.contains(&id)))
                || el.d_starts("M75 17")
                || el.d_starts("M98.2 32.2")
            {
                c.with_head.push(el.raw.to_owned());
            } else if el.d_starts("M86 89") {
                c.with_arm.push(el.raw.to_owned());
            } else {
                c.world.push(el.raw.to_owned());
            }
        }
    }
    for el in face {
        if el.y() < 62.0 && el.attr("stroke") != Some("#E8B44E") {
            c.eyes.push(el.raw.to_owned());
        } else {
            c.mouth.push(el.raw.to_owned());
        }
    }
    if let Some(arm) = raised {
        // The wink: its left arm raised with the hat (drawn after the
        // bow), the other left arm still on its belly, a prop of its own.
        let [x, y, rx, ry, turn] = c.arms[0];
        c.torso_back.push(format!(
            "<ellipse cx=\"{x}\" cy=\"{y}\" rx=\"{rx}\" ry=\"{ry}\" \
             transform=\"rotate({turn} {x} {y})\"{} />",
            c.arm_style
        ));
        c.arms[0] = arm;
        c.layers[0] = Layer::Mid;
    }
    c
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Mood, Secretary};

    #[test]
    fn every_drawing_is_cut_into_every_part() {
        let cuts = Mood::ALL
            .map(|m| (m.name(), cut(m.still())))
            .into_iter()
            .chain(
                [Secretary::Calm, Secretary::Waiting, Secretary::Stuck]
                    .map(|s| ("secretary", cut(s.still()))),
            );
        for (name, c) in cuts {
            for (part, raw) in [
                ("ear", &c.ear_l),
                ("feet", &c.foot_l),
                ("feet", &c.foot_r),
                ("body", &c.body),
                ("head", &c.head),
                ("patches", &c.patch_l),
                ("patches", &c.patch_r),
                ("nose", &c.nose),
                ("arms", &c.arm_style),
                ("ear", &c.ear.fill),
            ] {
                assert!(!raw.is_empty(), "{name}: its {part}");
            }
            // A sleeper's eyes are under its hat: its face is its mouth.
            assert!(!c.mouth.is_empty(), "{name}: its face");
            assert!(c.arms.iter().all(|a| a[2] > 0.0), "{name}: its arms");
        }
        // Every one has its bow but the panda at its laptop.
        for m in Mood::ALL {
            assert_eq!(
                cut(m.still()).bow.is_some(),
                m != Mood::Working,
                "{}",
                m.name()
            );
        }
        let hat = |m: Mood| cut(m.still()).hat;
        assert_eq!(hat(Mood::Waiting), Some([60.0, 89.0, 180.0]));
        assert_eq!(hat(Mood::Wink), Some([31.0, 46.0, -18.0]));
        let wink = cut(Mood::Wink.still());
        assert_eq!(wink.layers, [Layer::Mid, Layer::Back]);
        assert_eq!(cut(Mood::Waiting.still()).layers, [Layer::Front; 2]);
        assert_eq!(cut(Mood::Stuck.still()).ear.t, [1.0, 5.0, 68.0]);
        assert_eq!(
            cut(Secretary::Waiting.still()).dot.as_deref(),
            Some("#F5B44A")
        );
    }
}
