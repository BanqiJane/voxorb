//! Command-line options for galaxy seed, destination, game mode, and save paths.
use std::{
    fs, io,
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};
use voxorb_core::{
    galaxy::{CelestialBody, Galaxy, StarSystem},
    planets::{PlanetType, Richness},
    player::GameMode,
    voyage::CurrentLocation,
};

pub const HELP: &str = "\
Voxorb (方星) · 星际体素沙盒

用法   voxorb [--seed 整数] [--mode 模式] [目的地] [--debug | --save 文件]
       voxorb --import-web 网页存档.json --save 新文件.json

  --seed, --galaxy   选择星区种子（有符号 32 位，默认续玩，首次 12345）
  --system ID        恒星系，例如 home
  --body ID          行星或卫星，例如 p2、p2m1
  --planet 类型      life / mineral / ocean / desert / ice / scorched
  --life 旺盛度      sparse / normal / lush
  --mode 模式        survival / creative / spectator
  --debug            每次在 saves/debug 下新建独立存档，使用最新地形，默认开启 F3
  --save 文件        指定独立的本地存档
  --import-web 文件  转换网页端 mineweb_voyages_v1 的 JSON，完成后退出
  -h, --help         显示帮助

普通模式不指定目的地时恢复上次进度。调试启动命令为 cargo run --release -- --debug。";

#[derive(Debug)]
pub struct Launch {
    pub debug: bool,
    pub save: PathBuf,
    pub import_web: Option<PathBuf>,
    pub seed: Option<i32>,
    pub mode: Option<GameMode>,
    system: Option<String>,
    body: Option<String>,
    planet: Option<PlanetType>,
    life: Option<Richness>,
}

fn default_save() -> PathBuf {
    // Launching target/release/voxorb.exe in Explorer should find the same file as cargo run.
    if let Ok(exe) = std::env::current_exe() {
        if let Some(target) = exe.parent().and_then(|dir| dir.parent()) {
            if target.ends_with("target") {
                if let Some(root) = target
                    .parent()
                    .filter(|dir| dir.join("crates/voxorb").is_dir())
                {
                    return root.join("saves/voyages.json");
                }
            }
        }
    }
    "saves/voyages.json".into()
}

impl Default for Launch {
    fn default() -> Self {
        Self {
            debug: false,
            save: default_save(),
            import_web: None,
            seed: None,
            mode: None,
            system: None,
            body: None,
            planet: None,
            life: None,
        }
    }
}

impl Launch {
    pub fn parse(args: impl IntoIterator<Item = String>) -> Result<Option<Self>, String> {
        let mut args = args.into_iter();
        let mut opts = Self::default();
        let mut explicit_save = false;
        while let Some(flag) = args.next() {
            if matches!(flag.as_str(), "-h" | "--help") {
                return Ok(None);
            }
            if flag == "--debug" {
                opts.debug = true;
                continue;
            }
            let value = args
                .next()
                .filter(|v| !v.is_empty() && !v.starts_with("--"))
                .ok_or_else(|| format!("参数 {flag} 缺少值或无法识别"))?;
            let invalid = || format!("{flag} 的值无效，收到 {value}");
            match flag.as_str() {
                "--save" => {
                    explicit_save = true;
                    opts.save = value.into();
                }
                "--import-web" => opts.import_web = Some(value.into()),
                "--seed" | "--galaxy" => {
                    // JS converts any safe integer to the lower 32 bits (seed | 0).
                    let n: i64 = value.parse().map_err(|_| invalid())?;
                    if n.unsigned_abs() > (1u64 << 53) - 1 {
                        return Err(invalid());
                    }
                    opts.seed = Some(n as i32);
                }
                "--mode" => {
                    opts.mode = Some(match value.as_str() {
                        "creative" => GameMode::Creative,
                        "survival" => GameMode::Survival,
                        "spectator" => GameMode::Spectator,
                        _ => return Err(invalid()),
                    })
                }
                "--system" => opts.system = Some(value),
                "--body" => opts.body = Some(value),
                "--planet" => {
                    opts.planet = Some(match value.as_str() {
                        "life" => PlanetType::Life,
                        "ocean" => PlanetType::Ocean,
                        "mineral" => PlanetType::Mineral,
                        "desert" => PlanetType::Desert,
                        "ice" => PlanetType::Ice,
                        "scorched" => PlanetType::Scorched,
                        _ => return Err(invalid()),
                    })
                }
                "--life" => {
                    opts.life = Some(match value.as_str() {
                        "sparse" => Richness::Sparse,
                        "normal" => Richness::Normal,
                        "lush" => Richness::Lush,
                        _ => return Err(invalid()),
                    })
                }
                _ => return Err(format!("无法识别参数 {flag}")),
            }
        }
        if opts.debug && (explicit_save || opts.import_web.is_some()) {
            return Err("--debug 会自动创建新存档，不能同时指定 --save 或 --import-web".into());
        }
        if (opts.system.is_some() || opts.body.is_some())
            && (opts.planet.is_some() || opts.life.is_some())
        {
            return Err("按天体 ID 和按星球类型定位只能选一种".into());
        }
        if opts.life.is_some() && opts.planet.is_some_and(|p| p != PlanetType::Life) {
            return Err("--life 只适用于生命星球".into());
        }
        if opts.import_web.is_some()
            && (opts.has_destination() || opts.mode.is_some() || opts.seed.is_some())
        {
            return Err("导入时只需提供 --import-web 和 --save".into());
        }
        Ok(Some(opts))
    }

    /// Reserve the whole directory so two launches can never share a save or lock.
    pub fn new_debug_save(&self) -> io::Result<PathBuf> {
        let root = self.save.with_file_name("debug");
        fs::create_dir_all(&root)?;
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis();
        let pid = std::process::id();
        let mut attempt = 0;
        loop {
            let dir = root.join(format!("{stamp}-{pid}-{attempt}"));
            match fs::create_dir(&dir) {
                Ok(()) => return Ok(dir.join("voyages.json")),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => attempt += 1,
                Err(e) => return Err(e),
            }
        }
    }

    pub fn has_destination(&self) -> bool {
        self.system.is_some() || self.body.is_some() || self.planet.is_some() || self.life.is_some()
    }

    pub fn destination(
        &self,
        galaxy: &mut Galaxy,
        last: Option<&CurrentLocation>,
    ) -> Result<(StarSystem, CelestialBody), String> {
        if self.planet.is_some() || self.life.is_some() {
            let ty = self.planet.unwrap_or(PlanetType::Life);
            let life = self.life.unwrap_or(Richness::Normal);
            for system in &galaxy.starter_systems {
                if let Some(body) = system.planets.iter().find(|b| {
                    b.config.planet_type == ty
                        && (ty != PlanetType::Life || b.config.richness == life)
                }) {
                    return Ok((system.clone(), body.clone()));
                }
            }
            return Err(format!("当前星区的初始星系中没有匹配的{}", ty.label()));
        }
        let last = last.filter(|_| !self.has_destination());
        let sid = self
            .system
            .as_deref()
            .or_else(|| last.map(|l| l.system_id.as_str()))
            .unwrap_or("home");
        let system = galaxy
            .get_system(sid)
            .ok_or_else(|| format!("找不到恒星系 {sid}"))?;
        let id = self
            .body
            .as_deref()
            .or_else(|| last.map(|l| l.body_id.as_str()));
        let body = if let Some(id) = id {
            system
                .find_body(id)
                .ok_or_else(|| format!("找不到天体 {sid}/{id}"))?
        } else {
            system
                .planets
                .iter()
                .find(|p| p.config.planet_type == PlanetType::Life)
                .unwrap_or(&system.planets[0])
        }
        .clone();
        Ok((system, body))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn parse(line: &str) -> Result<Launch, String> {
        Launch::parse(line.split_whitespace().map(String::from)).map(Option::unwrap)
    }

    #[test]
    fn debug_is_a_switch_and_owns_its_save() {
        assert!(!parse("").unwrap().debug);
        assert!(parse("--debug").unwrap().debug);
        let opts = parse("--seed 42 --debug --mode creative --planet life").unwrap();
        assert!(opts.debug);
        assert_eq!(opts.seed, Some(42));
        assert_eq!(opts.mode, Some(GameMode::Creative));
        assert_eq!(opts.planet, Some(PlanetType::Life));
        assert!(parse("--save existing.json --debug").is_err());
        assert!(parse("--debug --save existing.json").is_err());
        assert!(parse("--debug --import-web web.json").is_err());
    }

    #[test]
    fn native_options_match_web_destinations() {
        let opts = parse("--galaxy 4294967295 --system home --body p2m1 --mode spectator").unwrap();
        assert_eq!(opts.seed, Some(-1));
        assert_eq!(opts.mode, Some(GameMode::Spectator));
        let mut galaxy = Galaxy::new(-1);
        assert!(opts.destination(&mut galaxy, None).unwrap().1.is_moon);
        let ocean = parse("--planet ocean").unwrap();
        assert_eq!(ocean.destination(&mut galaxy, None).unwrap().1.id, "p3");
        assert!(parse("--planet ice --life lush").is_err());
        assert!(parse("--planet ocean --system home").is_err());
        assert!(parse("--seed 1.2").is_err());
        assert!(parse("--body p77")
            .unwrap()
            .destination(&mut galaxy, None)
            .is_err());
    }
}
