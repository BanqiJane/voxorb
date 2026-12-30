//! The dressing room and the world share these meshes. Front is -Z.
use super::{sculpt::Sculpt, SIDES};
use bevy::prelude::*;
use voxorb_core::appearance::*;

const INK: u32 = 0x211923;
const IVORY: u32 = 0xfff5de;
const BRASS: u32 = 0xffc661;

pub fn upper_width(a: Look) -> f32 {
    match a.gender {
        Gender::Male => 1.,
        Gender::Female => 0.91,
    }
}

pub fn head(a: Look) -> Sculpt {
    let mut m = Sculpt::default();
    let female = a.gender == Gender::Female;
    let (half_width, corner, brow) = if female {
        (22., 5.7, 1.3)
    } else {
        (23., 4., 2.)
    };
    m.bevel([0., 21., 0.], [half_width * 2., 43., 43.], corner, a.skin);
    for s in SIDES {
        m.bevel([s * half_width, 16., 0.], [5., 9., 7.], 1.6, a.skin);
        let x = s * 10.;
        let angle = if a.eyes == Eyes::Focused {
            s * 0.2
        } else {
            s * 0.06
        };
        m.piece(
            [x, 24.5, -21.8],
            [9., brow, 1.],
            0.,
            Quat::from_rotation_z(angle),
            a.hair_color,
        );
        let h = match a.eyes {
            Eyes::Smile => 0.,
            Eyes::Focused => 5.5,
            Eyes::Round => 8.,
        };
        let lid = 17.5 + h * 0.5;
        if female {
            m.piece(
                [x + s * 5., lid + 0.8, -22.5],
                [3.6, 1.5, 1.4],
                0.,
                Quat::from_rotation_z(s * 0.48),
                INK,
            );
        }
        if a.eyes == Eyes::Smile {
            m.block([x, 18., -22.], [7., 2.5, 1.5], INK);
            m.block([x + s * 4., 16.5, -22.], [2., 3., 1.5], INK);
        } else {
            m.block([x, 17.5, -21.9], [9., h, 1.5], IVORY);
            m.block([x - s, 17.5, -22.8], [6., h, 1.], a.eye_color);
            m.block([x - s, 18.5, -23.4], [3.4, h - 2., 0.6], INK);
            m.block([x, lid, -22.7], [10., 1.4, 1.8], INK);
            m.block([x + 0.6, lid - 0.7, -24.], [2.1, 2., 0.6], 0xffffff);
        }
        if a.freckles {
            for (dx, y) in [(0., 12.), (3., 10.), (5., 12.5)] {
                m.block(
                    [s * (half_width - 11. + dx), y, -21.8],
                    [1.4, 1.4, 1.],
                    0xad5944,
                );
            }
        }
    }
    if female {
        m.block([0., 7.5, -21.8], [5., 1.6, 1.], 0xa83d50);
        for s in SIDES {
            m.block([s * 3., 8.5, -21.8], [1.5, 1.6, 1.], 0xa83d50);
        }
    } else {
        m.block([0., 7., -21.8], [7., 1.6, 1.], 0x813938);
        m.block([-4., 8., -21.8], [1.8, 2., 1.], 0x813938);
    }
    let c = a.hair_color;
    if a.hair != Hair::Shaved {
        m.bevel([0., 39., 0.], [49., 13., 47.], 3., c);
        m.bevel([0., 25., 18.], [49., 33., 12.], 3., c);
        for side in SIDES {
            m.bevel([side * 21., 29., -2.], [7., 20., 39.], 1.5, c);
        }
    }
    match a.hair {
        Hair::Crop => {
            for (x, y, w) in [
                (-15., 34., 13.),
                (-4., 37., 13.),
                (9., 39., 16.),
                (18., 34., 7.),
            ] {
                m.piece(
                    [x, y, -20.],
                    [w, 14., 10.],
                    1.7,
                    Quat::from_rotation_z(-0.17),
                    c,
                );
            }
            if a.hat == Hat::None {
                m.piece(
                    [-7., 45., -5.],
                    [21., 8., 30.],
                    2.,
                    Quat::from_rotation_z(-0.2),
                    c,
                );
            }
        }
        Hair::Bob => {
            for side in SIDES {
                m.bevel([side * 22.5, 19., 1.], [8., 35., 44.], 2., c);
                m.bevel([side * 19., 23., -20.], [6., 26., 8.], 1., c);
            }
            m.bevel([0., 14., 20.], [48., 27., 10.], 2., c);
            m.bevel([0., 34., -21.], [42., 13., 9.], 2., c);
        }
        Hair::Ponytail => {
            m.piece(
                [10., 34., -20.],
                [24., 12., 10.],
                2.,
                Quat::from_rotation_z(-0.32),
                c,
            );
            m.bevel([0., 28., 25.], [15., 15., 10.], 2., a.trim);
            m.piece(
                [0., 16., 33.],
                [17., 33., 15.],
                3.,
                Quat::from_rotation_x(-0.25),
                c,
            );
        }
        Hair::Curls => {
            for i in -2..=2 {
                let x = i as f32 * 10.;
                m.bevel([x, 35. - (i % 2) as f32 * 2., -19.], [14., 15., 15.], 4., c);
                m.bevel([x, 26., 19.], [15., 20., 15.], 4., c);
            }
        }
        Hair::Shaved => {}
    }
    match a.hat {
        Hat::None => {}
        Hat::Goggles => {
            m.bevel([0., 35., 0.], [56., 7., 55.], 2., a.leather);
            for s in SIDES {
                m.bevel([s * 11., 36., -26.], [18., 15., 7.], 2.6, BRASS);
                m.bevel([s * 11., 36., -29.5], [14., 11., 3.], 1.3, 0x23435a);
                m.block([s * 11. + 2., 37., -31.1], [6., 5., 0.8], 0x72dada);
                m.block([s * 11. + 4., 39., -31.6], [2., 2., 0.5], IVORY);
            }
        }
        Hat::Cap => {
            m.bevel([0., 42., 0.], [53., 15., 52.], 3., a.fabric);
            m.bevel([0., 35., -26.], [48., 4., 23.], 1.6, a.trim);
            m.block([0., 43., -26.], [10., 8., 1.5], a.trim);
        }
        Hat::Beanie => {
            m.bevel([0., 43., 0.], [52., 19., 51.], 4., a.fabric);
            m.bevel([0., 35., 0.], [55., 9., 55.], 2., a.trim);
            m.bevel([0., 55., 0.], [12., 11., 12.], 3., a.trim);
            m.block([13., 35., -28.], [6., 7., 1.5], IVORY);
        }
        Hat::Straw => {
            m.bevel([0., 36., 0.], [72., 4., 70.], 1.8, 0xf6ce77);
            m.bevel([0., 43., 0.], [54., 15., 54.], 3., 0xe6ad51);
            m.bevel([0., 40., 0.], [55., 5., 55.], 1.5, a.trim);
        }
    }
    m
}

fn sailor_uniform(m: &mut Sculpt, a: Look) {
    // The square back flap folds over each shoulder into a striped V.
    m.bevel([0., 121., 14.], [44., 23., 4.], 1., a.pants);
    m.block([0., 112.5, 16.2], [39., 1.6, 0.8], IVORY);
    for s in SIDES {
        m.block([s * 19., 122., 16.2], [1.5, 20., 0.8], IVORY);
        m.bevel([s * 15., 130., 0.], [15., 6., 30.], 1., a.pants);
        let collar = Quat::from_rotation_z(-s * 0.62);
        m.piece([s * 10., 121., -15.], [11., 28., 4.], 1., collar, a.pants);
        m.piece([s * 11.8, 120., -17.], [1.6, 27., 1.], 0., collar, IVORY);
        let ribbon = Quat::from_rotation_z(s * 0.34);
        m.piece([s * 4., 101., -17.], [5., 16., 3.], 0.7, ribbon, a.trim);
        m.piece([s * 6., 110., -18.], [10., 8., 5.], 1., ribbon, a.trim);
    }
    m.bevel([0., 110., -20.], [6., 7., 6.], 1., a.trim);
    m.bevel([0., 76., 0.], [47., 5., 30.], 1., a.pants);
}

fn gakuran(m: &mut Sculpt, a: Look) {
    m.bevel([0., 133., 0.], [31., 6., 25.], 1.5, IVORY);
    m.bevel([0., 131., 0.], [33., 8., 27.], 1.5, a.fabric);
    m.block([0., 102., -14.], [4., 56., 2.], INK);
    for y in [82., 93., 104., 115., 126.] {
        m.bevel([0., y, -16.], [3.6, 3.6, 2.5], 0.8, a.trim);
    }
    m.bevel([12., 112., -14.], [12., 11., 3.], 1., a.fabric);
    m.block([12., 117., -15.7], [12., 1.7, 1.], INK);
    m.piece(
        [12., 113., -16.],
        [3.5, 3.5, 1.],
        0.,
        Quat::from_rotation_z(0.785),
        a.trim,
    );
    for s in SIDES {
        m.bevel([s * 13., 88., -14.], [14., 4., 3.], 0.8, a.fabric);
    }
    m.bevel([0., 75., 0.], [47., 8., 30.], 1., a.fabric);
}

pub fn chest(a: Look) -> Sculpt {
    let mut m = Sculpt::default();
    m.bevel([0., 134., 0.], [23., 13., 20.], 2., a.skin);
    m.bevel([0., 101., 0.], [46., 62., 28.], 3., a.fabric);
    m.bevel([0., 73., 0.], [46.5, 13., 29.], 2., a.pants);
    match a.top {
        Top::SailorUniform => sailor_uniform(&mut m, a),
        Top::Gakuran => gakuran(&mut m, a),
        Top::Jacket => {
            m.block([0., 106., -14.], [17., 49., 2.], IVORY);
            for s in SIDES {
                m.bevel([s * 14., 105., -14.], [14., 51., 6.], 1.8, a.fabric);
                m.piece(
                    [s * 10., 123., -17.],
                    [6., 19., 3.],
                    1.,
                    Quat::from_rotation_z(-s * 0.42),
                    a.trim,
                );
                m.bevel([s * 14., 93., -17.], [11., 12., 4.], 1., a.fabric);
                m.block([s * 14., 94., -19.], [2.5, 2.5, 1.], BRASS);
                m.block([s * 14., 98., -19.], [11., 2., 1.], a.trim);
            }
            m.bevel([0., 80., 0.], [47., 7., 32.], 1., a.leather);
            m.block([0., 80., -17.], [10., 7., 3.], BRASS);
        }
        Top::Hoodie => {
            m.bevel([0., 121., 13.], [43., 24., 19.], 5., a.fabric);
            m.bevel([0., 131., 0.], [40., 10., 34.], 3., a.fabric);
            m.bevel([0., 92., -14.], [30., 16., 6.], 2., a.fabric);
            m.block([0., 84., -16.], [26., 2., 2.], a.trim);
            m.bevel([0., 76., 0.], [47., 6., 30.], 1., a.trim);
            for s in SIDES {
                m.block([6. * s, 119. - s * 2., -16.], [2., 19., 2.], IVORY);
                m.block([6. * s, 109. - s * 2., -16.], [2.5, 4., 2.5], a.trim);
            }
        }
        Top::Sailor => {
            for y in [87., 101., 115.] {
                m.bevel([0., y, 0.], [46.8, 6., 28.8], 2., IVORY);
            }
            m.bevel([0., 130., 0.], [45., 7., 31.], 2., a.trim);
            for s in SIDES {
                m.piece(
                    [s * 6., 123., -15.],
                    [6., 19., 3.],
                    1.,
                    Quat::from_rotation_z(-s * 0.62),
                    a.trim,
                );
            }
        }
        Top::Suit => {
            m.bevel([0., 110., 0.], [48., 31., 32.], 3., IVORY);
            m.bevel([0., 109., -17.], [30., 17., 5.], 1., a.pants);
            m.block([-5., 109., -20.], [13., 9., 2.], 0x5acde0);
            for y in [106., 112.] {
                m.block([7., y, -20.], [7., 3., 2.], a.trim);
            }
            m.bevel([0., 81., 0.], [47., 8., 30.], 1., a.trim);
        }
    }
    match a.accessory {
        Accessory::None => {}
        Accessory::Pack => {
            m.bevel([0., 101., 21.], [38., 41., 19.], 4., a.leather);
            m.bevel([0., 98., 31.], [31., 22., 7.], 2., a.leather);
            m.bevel([0., 121., 22.], [45., 12., 14.], 3., a.trim);
            for s in SIDES {
                m.bevel([s * 12., 115., 25.], [4., 25., 18.], 1., a.pants);
                m.block([s * 12., 105., 35.], [6., 5., 2.], BRASS);
                m.bevel([s * 18., 117., 0.], [5., 36., 37.], 2., a.leather);
            }
            m.piece(
                [0., 97., 35.],
                [10., 10., 2.],
                0.,
                Quat::from_rotation_z(0.785),
                a.trim,
            );
        }
        Accessory::Scarf => {
            m.bevel([0., 132., 0.], [45., 12., 37.], 3., a.trim);
            m.piece(
                [-10., 117., -19.],
                [10., 27., 5.],
                1.,
                Quat::from_rotation_z(-0.24),
                a.trim,
            );
            m.piece(
                [-12., 108., -21.5],
                [10., 3., 1.],
                0.,
                Quat::from_rotation_z(-0.24),
                IVORY,
            );
        }
        Accessory::Cape => {
            m.bevel([0., 131., 0.], [45., 8., 34.], 2., a.trim);
            m.piece(
                [0., 94., 26.],
                [50., 79., 5.],
                1.,
                Quat::from_rotation_x(-0.24),
                a.trim,
            );
            m.piece(
                [0., 60., 34.5],
                [50., 5., 5.5],
                1.,
                Quat::from_rotation_x(-0.24),
                IVORY,
            );
            m.piece(
                [0., 102., 28.],
                [17., 17., 2.],
                0.,
                Quat::from_rotation_x(-0.24) * Quat::from_rotation_z(0.785),
                IVORY,
            );
        }
    }
    if a.bottom == Bottom::Skirt {
        for (y, w) in [(71., 48.), (63., 52.), (55., 56.)] {
            m.bevel([0., y, 0.], [w, 9., w - 16.], 2., a.pants);
        }
        if a.top == Top::SailorUniform {
            m.bevel([0., 47., 0.], [59., 10., 43.], 2., a.pants);
            for s in SIDES {
                for i in -3..=3 {
                    m.piece(
                        [i as f32 * 7.5, 57., s * 19.6],
                        [6.5, 30., 3.],
                        0.7,
                        Quat::from_rotation_x(-s * 0.20) * Quat::from_rotation_y(s * 0.16),
                        a.pants,
                    );
                }
            }
            m.bevel([0., 44., 0.], [59.6, 1.8, 48.6], 0.7, IVORY);
        } else {
            m.bevel([0., 53., 0.], [56.4, 3., 40.4], 1., a.trim);
        }
    }
    m
}

pub fn sleeve(a: Look) -> Sculpt {
    let mut m = Sculpt::default();
    if a.top == Top::Sailor {
        m.bevel([0., -10., 0.], [18., 23., 19.], 2.5, a.fabric);
        m.bevel([0., -27., 0.], [16., 15., 17.], 2., a.skin);
        m.bevel([0., -21., 0.], [19., 5., 20.], 1., IVORY);
    } else {
        m.bevel([0., -16., 0.], [18., 35., 19.], 2.5, a.fabric);
        if !matches!(a.top, Top::Gakuran | Top::SailorUniform) {
            m.bevel([0., -12., 0.], [18.6, 5., 19.6], 1., a.trim);
        }
        if a.top == Top::Suit {
            m.bevel([0., -5., 0.], [21., 12., 22.], 3., IVORY);
        }
    }
    m
}

pub const PALM_DISTANCE: f32 = 0.28;

/// The view model pivots at the grip. Include the upper sleeve so the elbow
/// stays covered even when lifting a bucket or swinging a tool.
pub(crate) fn view_arm(a: Look) -> Mesh {
    let mut arm = forearm(a);
    let upper = sleeve(a)
        .build()
        .scaled_by(Vec3::new(upper_width(a), 1., 1.))
        .translated_by(Vec3::Y * crate::rowing::UPPER_ARM);
    arm.merge(&upper);
    arm.translated_by(Vec3::Y * PALM_DISTANCE)
}

/// Both cameras use the same elbow-local mesh, including the dyed cuff and palm.
pub fn forearm(a: Look) -> Mesh {
    let mut m = Sculpt::default();
    let sleeve = if a.top == Top::Sailor {
        a.skin
    } else {
        a.fabric
    };
    let palm = if a.gloves { a.leather } else { a.skin };
    m.bevel([0., -9., 0.], [16., 22., 17.], 2., sleeve);
    match a.top {
        Top::SailorUniform => {
            m.bevel([0., -17., 0.], [17.5, 9., 18.5], 1., a.pants);
            for y in [-15., -18.5] {
                m.bevel([0., y, 0.], [18., 1.3, 19.], 0.5, IVORY);
            }
        }
        Top::Gakuran => {
            m.bevel([0., -18., 0.], [17., 6., 18.], 1., a.fabric);
            for y in [-12., -17.] {
                m.bevel([0., y, -9.], [2.6, 2.6, 1.8], 0.5, a.trim);
            }
        }
        _ => m.bevel([0., -18., 0.], [17., 6., 18.], 1., a.trim),
    }
    m.bevel([0., -PALM_DISTANCE * 100., 0.], [16., 17., 17.], 2.5, palm);
    m.build().scaled_by(Vec3::new(upper_width(a), 1., 1.))
}

pub fn thigh(a: Look, side: f32) -> Sculpt {
    let mut m = Sculpt::default();
    m.bevel([0., -16., 0.], [21., 37., 23.], 2., a.pants);
    if a.bottom == Bottom::Cargo {
        m.bevel([side * 10., -16., 0.], [5., 15., 16.], 1., a.pants);
        m.block([side * 12.5, -12., 0.], [1., 3., 15.], a.trim);
    } else if a.bottom != Bottom::Slacks {
        m.bevel([0., -31., 0.], [21.4, 9., 23.4], 1., a.skin);
        if a.bottom == Bottom::Shorts {
            m.bevel([0., -25., 0.], [22., 5., 24.], 1., a.trim);
        }
    }
    m
}

pub fn shin(a: Look) -> Sculpt {
    let mut m = Sculpt::default();
    let cloth = if matches!(a.bottom, Bottom::Cargo | Bottom::Slacks) {
        a.pants
    } else if a.shoes == Shoes::Loafers {
        IVORY
    } else {
        a.skin
    };
    m.bevel([0., -12., 0.], [18., 28., 20.], 2., cloth);
    if a.bottom == Bottom::Slacks {
        m.bevel([0., -13., 0.], [20., 30., 22.], 1.5, a.pants);
    }
    let (h, sole) = match a.shoes {
        Shoes::Boots => (24., INK),
        Shoes::Trainers => (12., IVORY),
        Shoes::HighTops => (19., IVORY),
        Shoes::Loafers => (10., INK),
    };
    m.bevel([0., -33., -3.5], [21., 5., 30.], 1.4, sole);
    m.bevel([0., -27., -3.5], [20., 10., 29.], 2., a.leather);
    m.bevel([0., -32. + h * 0.5, 0.], [20., h, 22.], 2., a.leather);
    if a.shoes == Shoes::Loafers {
        m.bevel([0., -23., -11.], [20.5, 4., 6.], 1., a.leather);
        m.block([0., -21., -11.], [8., 1., 2.], BRASS);
    } else {
        m.bevel([0., -33. + h, 0.], [21., 4., 23.], 1., a.trim);
    }
    if matches!(a.shoes, Shoes::Trainers | Shoes::HighTops) {
        m.block([0., -27., -18.], [13., 3., 1.], IVORY);
    }
    m
}
