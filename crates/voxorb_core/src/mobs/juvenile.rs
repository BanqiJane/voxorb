//! A juvenile keeps its species and entity ID. Frogs have a distinct larval form.
use super::{aquatic, mob_spec, Mob, MobKind, MobSpec, World};
use crate::block_ids::is_water;
use crate::shapes::{aabb_blocked, BlockAccess};

pub const JUVENILE_GROWTH_SECONDS: f32 = 120.;

impl MobKind {
    pub fn model_scale(self, juvenile: bool) -> f32 {
        if juvenile && !matches!(self, Self::Tadpole | Self::Zombie) {
            0.58
        } else {
            1.
        }
    }

    pub(crate) fn stage_spec(self, juvenile: bool) -> MobSpec {
        if !juvenile || self == Self::Zombie {
            return mob_spec(self);
        }
        if matches!(self, Self::Frog | Self::Tadpole) {
            return mob_spec(Self::Tadpole);
        }
        let mut spec = mob_spec(self);
        let scale = self.model_scale(true);
        spec.width *= scale;
        spec.height *= scale;
        spec.hp = (spec.hp + 1) / 2;
        spec.egg_item = None;
        spec.drops = &[];
        spec.name = match self {
            Self::Pig => "猪仔",
            Self::Cow => "牛犊",
            Self::Sheep => "羊羔",
            Self::Chicken => "雏鸡",
            Self::Duck => "雏鸭",
            Self::Goose => "雏鹅",
            _ => spec.name,
        };
        spec
    }
}

impl Mob {
    pub fn is_juvenile(&self) -> bool {
        self.juvenile_age.is_some()
    }

    pub fn is_newborn(&self) -> bool {
        self.juvenile_age.is_some_and(|age| age < 2.)
    }

    pub fn spec(&self) -> MobSpec {
        self.kind.stage_spec(self.is_juvenile())
    }

    pub fn make_juvenile(&mut self, age_seconds: f32) {
        let young = self.kind.stage_spec(true);
        if young.hostile {
            return;
        }
        self.kind = young.kind;
        self.hp = young.hp;
        self.juvenile_age = Some(age_seconds.clamp(0., JUVENILE_GROWTH_SECONDS));
    }

    pub(super) fn grow(&mut self, world: &World, dt: f32) {
        if self.kind.is_aquatic()
            && !is_water(world.get_block(
                self.x.floor() as i32,
                self.y.floor() as i32,
                self.z.floor() as i32,
            ))
        {
            return;
        }
        let Some(age) = &mut self.juvenile_age else {
            return;
        };
        *age = (*age + dt).min(JUVENILE_GROWTH_SECONDS);
        if *age < JUVENILE_GROWTH_SECONDS {
            return;
        }
        if self.kind == MobKind::Tadpole {
            aquatic::grow_tadpole(self, world);
            return;
        }
        // Keep moving at the smaller size until the adult fits.
        let adult = mob_spec(self.kind);
        if self.kind.is_aquatic() {
            if !aquatic::fit_adult(self, world, &adult) {
                return;
            }
        } else {
            let r = adult.width * 0.5;
            if aabb_blocked(
                world,
                self.x - r,
                self.y,
                self.z - r,
                self.x + r,
                self.y + adult.height,
                self.z + r,
            ) {
                return;
            }
        }
        self.hp += adult.hp - self.spec().hp;
        self.juvenile_age = None;
    }
}
