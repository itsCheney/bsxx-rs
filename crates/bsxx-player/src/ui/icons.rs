//! The app's icons, as strokes and filled shapes in a square of 24.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Play,
    Settings,
    Plus,
    Back,
    Next,
    Folder,
    Disc,
    Menu,
    Hide,
    Log,
    Auto,
    Skip,
    Save,
    Load,
    Voice,
    Outfit,
    Status,
    Exit,
    Close,
}

type P = (f64, f64);

pub enum Part {
    /// A line through the points.
    Line(&'static [P]),
    /// A filled polygon.
    Fill(&'static [P]),
    /// An arc: centre, radius, start and length in degrees (clockwise from
    /// the right).
    Arc(P, f64, f64, f64),
}

/// Half the width of a stroke.
const HALF: f64 = 1.0;

fn to_segment(p: P, a: P, b: P) -> f64 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len = dx * dx + dy * dy;
    let t = if len == 0.0 {
        0.0
    } else {
        (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len).clamp(0.0, 1.0)
    };
    (p.0 - a.0 - t * dx).hypot(p.1 - a.1 - t * dy)
}

impl Part {
    /// Distance from the drawn edge, negative inside.
    pub fn distance(&self, p: P) -> f64 {
        match self {
            Part::Line(v) => {
                v.windows(2)
                    .map(|s| to_segment(p, s[0], s[1]))
                    .fold(f64::MAX, f64::min)
                    - HALF
            }
            Part::Fill(v) => {
                let (mut d, mut inside) = (f64::MAX, false);
                for i in 0..v.len() {
                    let (a, b) = (v[i], v[(i + 1) % v.len()]);
                    d = d.min(to_segment(p, a, b));
                    if (a.1 > p.1) != (b.1 > p.1)
                        && p.0 < (b.0 - a.0) * (p.1 - a.1) / (b.1 - a.1) + a.0
                    {
                        inside = !inside;
                    }
                }
                // Slightly rounded corners, as the strokes have.
                (if inside { -d } else { d }) - 0.4
            }
            Part::Arc(c, r, from, len) => {
                let (dx, dy) = (p.0 - c.0, p.1 - c.1);
                let at = (dy.atan2(dx).to_degrees() - from).rem_euclid(360.0);
                if at <= *len {
                    return (dx.hypot(dy) - r).abs() - HALF;
                }
                let end = |a: f64| {
                    let a = a.to_radians();
                    (p.0 - c.0 - r * a.cos()).hypot(p.1 - c.1 - r * a.sin())
                };
                end(*from).min(end(from + len)) - HALF
            }
        }
    }
}

impl Icon {
    pub fn parts(self) -> &'static [Part] {
        use Part::{Arc, Fill, Line};
        match self {
            Icon::Play => &[Fill(&[(7.0, 4.5), (7.0, 19.5), (19.5, 12.0)])],
            Icon::Settings => &[
                Line(&[(4.0, 7.0), (13.0, 7.0)]),
                Line(&[(17.0, 7.0), (20.0, 7.0)]),
                Line(&[(4.0, 17.0), (7.0, 17.0)]),
                Line(&[(11.0, 17.0), (20.0, 17.0)]),
                Arc((15.0, 7.0), 2.0, 0.0, 360.0),
                Arc((9.0, 17.0), 2.0, 0.0, 360.0),
            ],
            Icon::Plus => &[
                Line(&[(12.0, 5.0), (12.0, 19.0)]),
                Line(&[(5.0, 12.0), (19.0, 12.0)]),
            ],
            Icon::Back => &[Line(&[(15.0, 5.0), (8.0, 12.0), (15.0, 19.0)])],
            Icon::Next => &[Line(&[(9.0, 5.0), (16.0, 12.0), (9.0, 19.0)])],
            Icon::Folder => &[Line(&[
                (3.0, 7.0),
                (4.0, 5.0),
                (9.0, 5.0),
                (11.0, 7.5),
                (19.5, 7.5),
                (21.0, 9.0),
                (21.0, 18.0),
                (20.0, 19.0),
                (4.0, 19.0),
                (3.0, 18.0),
                (3.0, 7.0),
            ])],
            Icon::Disc => &[
                Arc((12.0, 12.0), 8.5, 0.0, 360.0),
                Arc((12.0, 12.0), 2.5, 0.0, 360.0),
            ],
            Icon::Menu => &[
                Line(&[(4.0, 7.0), (20.0, 7.0)]),
                Line(&[(4.0, 12.0), (20.0, 12.0)]),
                Line(&[(4.0, 17.0), (20.0, 17.0)]),
            ],
            Icon::Hide => &[
                Arc((12.0, 16.5), 10.0, 207.0, 126.0),
                Arc((12.0, 7.5), 10.0, 27.0, 126.0),
                Line(&[(4.0, 20.0), (20.0, 4.0)]),
            ],
            Icon::Log => &[
                Line(&[(5.0, 6.0), (19.0, 6.0)]),
                Line(&[(5.0, 11.0), (19.0, 11.0)]),
                Line(&[(5.0, 16.0), (13.0, 16.0)]),
                Line(&[(19.0, 20.0), (19.0, 15.0)]),
                Line(&[(16.5, 17.5), (19.0, 15.0), (21.5, 17.5)]),
            ],
            Icon::Auto => &[
                Arc((12.0, 12.0), 7.5, 0.0, 313.0),
                Line(&[(19.5, 3.0), (19.5, 7.5), (15.0, 7.5)]),
                Fill(&[(10.5, 9.0), (10.5, 15.0), (15.0, 12.0)]),
            ],
            Icon::Skip => &[
                Fill(&[(4.0, 6.0), (4.0, 18.0), (12.0, 12.0)]),
                Fill(&[(12.0, 6.0), (12.0, 18.0), (20.0, 12.0)]),
            ],
            Icon::Save => &[
                Line(&[(12.0, 4.0), (12.0, 14.0)]),
                Line(&[(8.0, 10.5), (12.0, 14.5), (16.0, 10.5)]),
                Line(&[(5.0, 19.0), (19.0, 19.0)]),
            ],
            Icon::Load => &[
                Line(&[(12.0, 15.0), (12.0, 5.0)]),
                Line(&[(8.0, 8.5), (12.0, 4.5), (16.0, 8.5)]),
                Line(&[(5.0, 19.0), (19.0, 19.0)]),
            ],
            Icon::Voice => &[
                Line(&[
                    (4.0, 10.0),
                    (4.0, 14.0),
                    (7.5, 14.0),
                    (12.0, 18.0),
                    (12.0, 6.0),
                    (7.5, 10.0),
                    (4.0, 10.0),
                ]),
                Arc((12.5, 12.0), 4.0, -42.0, 84.0),
                Arc((12.5, 12.0), 7.5, -42.0, 84.0),
            ],
            Icon::Outfit => &[Line(&[
                (9.0, 4.0),
                (4.0, 7.0),
                (6.0, 11.0),
                (8.0, 10.0),
                (8.0, 20.0),
                (16.0, 20.0),
                (16.0, 10.0),
                (18.0, 11.0),
                (20.0, 7.0),
                (15.0, 4.0),
                (12.0, 6.5),
                (9.0, 4.0),
            ])],
            Icon::Status => &[
                Line(&[(6.0, 19.0), (6.0, 13.0)]),
                Line(&[(12.0, 19.0), (12.0, 5.0)]),
                Line(&[(18.0, 19.0), (18.0, 10.0)]),
            ],
            Icon::Exit => &[
                Line(&[(10.0, 5.0), (5.0, 5.0), (5.0, 19.0), (10.0, 19.0)]),
                Line(&[(14.0, 8.0), (18.0, 12.0), (14.0, 16.0)]),
                Line(&[(18.0, 12.0), (9.0, 12.0)]),
            ],
            Icon::Close => &[
                Line(&[(6.0, 6.0), (18.0, 18.0)]),
                Line(&[(18.0, 6.0), (6.0, 18.0)]),
            ],
        }
    }
}
