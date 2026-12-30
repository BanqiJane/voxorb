//! Cosmetic choices belong to the traveler, independently of armor and inventory.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Gender {
    Male,
    Female,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Hair {
    Crop,
    Bob,
    Ponytail,
    Curls,
    Shaved,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Eyes {
    Round,
    Focused,
    Smile,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Hat {
    None,
    Cap,
    Beanie,
    Straw,
    Goggles,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Top {
    Jacket,
    Hoodie,
    Sailor,
    Suit,
    SailorUniform,
    Gakuran,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Bottom {
    Cargo,
    Shorts,
    Skirt,
    Slacks,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Shoes {
    Boots,
    Trainers,
    HighTops,
    Loafers,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Accessory {
    None,
    Scarf,
    Pack,
    Cape,
}

/// Colors are sRGB, packed as 0xRRGGBB.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Look {
    pub gender: Gender,
    pub skin: u32,
    pub hair: Hair,
    pub hair_color: u32,
    pub eyes: Eyes,
    pub eye_color: u32,
    pub freckles: bool,
    pub hat: Hat,
    pub top: Top,
    pub bottom: Bottom,
    pub shoes: Shoes,
    pub accessory: Accessory,
    pub gloves: bool,
    pub fabric: u32,
    pub trim: u32,
    pub pants: u32,
    pub leather: u32,
}

impl Default for Look {
    fn default() -> Self {
        Self {
            gender: Gender::Male,
            skin: 0xefad7c,
            hair: Hair::Crop,
            hair_color: 0x482b2a,
            eyes: Eyes::Round,
            eye_color: 0x196d76,
            freckles: true,
            hat: Hat::Goggles,
            top: Top::Jacket,
            bottom: Bottom::Cargo,
            shoes: Shoes::Boots,
            accessory: Accessory::Pack,
            gloves: true,
            fabric: 0x188c8b,
            trim: 0xffb84d,
            pants: 0x30405a,
            leather: 0x84432b,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Wardrobe {
    pub worn: Look,
    pub outfits: [Option<Look>; 3],
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{player::PlayerState, voyage::TravelerSave};

    #[test]
    fn traveler_keeps_outfits_and_loads_older_saves() {
        let mut player = PlayerState::new([0.; 3]);
        player.wardrobe.worn.gender = Gender::Female;
        player.wardrobe.worn.hair = Hair::Ponytail;
        player.wardrobe.worn.fabric = 0x3280ed;
        player.wardrobe.outfits[1] = Some(player.wardrobe.worn);
        player.wardrobe.worn.hat = Hat::Straw;
        let save = TravelerSave::capture(&player, &Default::default(), std::iter::empty());
        let mut json = serde_json::to_value(&save).unwrap();
        let mut loaded = PlayerState::new([0.; 3]);
        serde_json::from_value::<TravelerSave>(json.clone())
            .unwrap()
            .restore(&mut loaded);
        assert_eq!(loaded.wardrobe, player.wardrobe);
        json["wardrobe"]["worn"]
            .as_object_mut()
            .unwrap()
            .remove("gender");
        json["wardrobe"]["outfits"][1]
            .as_object_mut()
            .unwrap()
            .remove("gender");
        serde_json::from_value::<TravelerSave>(json.clone())
            .unwrap()
            .restore(&mut loaded);
        assert_eq!(loaded.wardrobe.worn.gender, Gender::Male);
        assert_eq!(loaded.wardrobe.worn.hat, Hat::Straw);
        assert_eq!(loaded.wardrobe.outfits[1].unwrap().gender, Gender::Male);
        assert_eq!(loaded.wardrobe.outfits[1].unwrap().hair, Hair::Ponytail);
        json.as_object_mut().unwrap().remove("wardrobe");
        serde_json::from_value::<TravelerSave>(json)
            .unwrap()
            .restore(&mut loaded);
        assert_eq!(loaded.wardrobe, Wardrobe::default());
    }
}
