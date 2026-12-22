//! `ih-tools`: inspect game data through the same file system the engine uses.

mod coverage;
mod draw_check;
mod map_check;
mod nav_check;
mod sim_run;

use std::path::PathBuf;

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};
use ih_vfs::{Installs, ModProfile, Vfs};

#[derive(Parser)]
#[command(version, about)]
struct Cli {
    /// Mod profile (TOML). Defaults to the stock game.
    #[arg(long, global = true)]
    profile: Option<PathBuf>,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Show the detected game installs.
    Installs,
    /// List mounted archives in mount order.
    Archives,
    /// List files. The pattern is a folder plus a file mask, e.g. "Data\INI\Object\*.ini".
    Ls {
        #[arg(default_value = "*")]
        pattern: String,
        /// Only the folder itself, not subfolders (archives always recurse, as in the original).
        #[arg(long)]
        shallow: bool,
    },
    /// Show which source provides a file, and what it overrides.
    Which { path: String },
    /// Copy files out of the virtual file system. The pattern works as for `ls`.
    Extract { pattern: String, out: PathBuf },
    /// Print a text file to stdout.
    Cat { path: String },
    /// Resolve and decode UI sound assets without opening an audio device.
    AudioCheck {
        /// AudioEvent names. Omit to check every UI event's base sounds.
        names: Vec<String>,
        /// Treat names as FX lists and check their Sound entries.
        #[arg(long)]
        fx: bool,
        /// Treat names as EVA events for this side (mutually exclusive with --fx).
        #[arg(long, conflicts_with = "fx")]
        eva_side: Option<String>,
    },
    /// Open the native output device and submit one short GUI click.
    AudioDeviceCheck,
    /// Render a sound, dialogue or music event to WAV through the real mixer.
    AudioRender {
        name: String,
        #[arg(long, default_value = "out/audio-review.wav")]
        out: PathBuf,
        #[arg(long, default_value_t = 3)]
        seconds: u32,
    },
    /// Probe VFS music streams without an output device. Defaults to Shell.
    MusicCheck { names: Vec<String> },
    /// Print the INI files the game loads at startup, in order, with where each comes from.
    LoadOrder,
    /// Decode textures: save one as PNG, or check every texture the game can load.
    Textures {
        /// Texture name as a model refers to it (e.g. avcrusader.tga). Omit to scan all.
        name: Option<String>,
        /// Write the decoded texture here (PNG).
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Render a model to a PNG, offscreen.
    Render {
        /// Model name, e.g. AVCrusader.
        name: String,
        #[arg(long, default_value = "out/render.png")]
        out: PathBuf,
        /// Animation (`SKELETON.ANIM` or file name) and frame to pose the model.
        #[arg(long)]
        anim: Option<String>,
        #[arg(long, default_value_t = 0.0)]
        frame: f32,
        #[arg(long, default_value_t = 512)]
        size: u32,
        /// Camera yaw and pitch in degrees.
        #[arg(long, default_value_t = -135.0)]
        yaw: f32,
        #[arg(long, default_value_t = 35.0)]
        pitch: f32,
        /// House colour as RRGGBB hex (default: USA blue).
        #[arg(long, default_value = "1e5aff")]
        house: String,
        /// Sub-objects to hide (prefix of the mesh name), e.g. TURRETFX.
        #[arg(long, value_delimiter = ',')]
        hide: Vec<String>,
    },
    /// Render several models into one grid image (left to right, top to bottom).
    Sheet {
        /// Models as NAME or NAME:RRGGBB (house colour).
        names: Vec<String>,
        #[arg(long, default_value = "out/sheet.png")]
        out: PathBuf,
        #[arg(long, default_value_t = 384)]
        cell: u32,
        #[arg(long, default_value_t = 3)]
        columns: u32,
        #[arg(long, default_value_t = -110.0, allow_hyphen_values = true)]
        yaw: f32,
        #[arg(long, default_value_t = 35.0)]
        pitch: f32,
        /// Sub-objects to hide (prefix of the mesh name).
        #[arg(long, value_delimiter = ',', default_value = "TURRETFX,MUZZLE")]
        hide: Vec<String>,
    },
    /// Parse W3D models: describe one file, or check every .w3d the game can load.
    Models {
        /// Model file name (e.g. AVCrusader or Art\W3D\AVCrusader.w3d). Omit to scan all.
        name: Option<String>,
    },
    /// Draw a window layout offscreen to a PNG (images and colours; no text yet).
    UiRender {
        /// Layout file, e.g. Menus\MainMenu.wnd.
        name: String,
        #[arg(long, default_value = "out/ui.png")]
        out: PathBuf,
        #[arg(long, default_value_t = 800)]
        width: u32,
        #[arg(long, default_value_t = 600)]
        height: u32,
    },
    /// Run the menus headless: click windows by name in order, report, optionally draw the last screen.
    Shell {
        /// Window names to click, e.g. MainMenu.wnd:ButtonSinglePlayer.
        clicks: Vec<String>,
        #[arg(long)]
        out: Option<PathBuf>,
        #[arg(long, default_value_t = 800)]
        width: u32,
        #[arg(long, default_value_t = 600)]
        height: u32,
    },
    /// Parse window layouts (.wnd): describe one, or check every layout the game can load.
    Wnd {
        /// Layout file (e.g. Menus\MainMenu.wnd or Window\Menus\MainMenu.wnd). Omit to scan all.
        name: Option<String>,
    },
    /// Script coverage: actions and conditions used by the skirmish and multiplayer
    /// scripts (.scb) and every map, by internal name.
    Scripts {
        /// Only this .scb (e.g. Data\Scripts\SkirmishScripts.scb) or map name.
        source: Option<String>,
        /// List every name with its count instead of a summary.
        #[arg(long)]
        all: bool,
    },
    /// Run the skirmish AI scripts headless: an AI general on a map, for a while.
    SkirmishScripts {
        #[arg(default_value = "Tournament Desert")]
        map: String,
        /// The AI's PlayerTemplate.
        #[arg(long, default_value = "FactionAmerica")]
        faction: String,
        #[arg(long, default_value = "normal")]
        difficulty: String,
        #[arg(long, default_value_t = 1800)]
        frames: u32,
        /// Dump assigned script definitions and parameter values before running.
        #[arg(long)]
        dump: bool,
        /// Give the other slot an AI faction too, for complete-match verification.
        #[arg(long)]
        opponent: Option<String>,
        /// Fail unless the match reaches a victory/draw before the frame limit.
        #[arg(long)]
        require_result: bool,
    },
    /// Read map files: describe one (name or path) or scan every map.
    Maps {
        /// Map name (e.g. "Tournament Desert") or path. Omit to scan all.
        name: Option<String>,
        /// List objects within R of X,Y instead: `--near X,Y,R`.
        #[arg(long, value_delimiter = ',')]
        near: Option<Vec<f32>>,
        /// When scanning, list the maps that place objects whose template name
        /// contains any of these (case-insensitive), with counts.
        #[arg(long, value_delimiter = ',')]
        uses: Vec<String>,
    },
    /// Build and validate road, bridge and water geometry without a GPU.
    MapCheck { name: Option<String> },
    /// Parse every object's model condition states and check their models and animations.
    DrawCheck,
    /// Inspect bridge navigation layers, entry clearance and bank-to-bank routes.
    NavCheck {
        name: String,
        #[arg(long, default_value_t = 5.0)]
        radius: f32,
        #[arg(long, value_delimiter = ',', requires = "to")]
        from: Option<Vec<f32>>,
        #[arg(long, value_delimiter = ',', requires = "from")]
        to: Option<Vec<f32>>,
    },
    /// Replay a simulation command log twice and compare every tick's state hash.
    SimRun {
        scenario: PathBuf,
        #[arg(long)]
        trace: Option<PathBuf>,
        /// Print this object's movement every 15 frames.
        #[arg(long)]
        watch: Option<u32>,
        /// Frames between --watch lines.
        #[arg(long, default_value_t = 15)]
        watch_every: u32,
    },
    /// Render a map offscreen to PNG.
    MapRender {
        /// Map name or path.
        name: String,
        #[arg(long, default_value = "out/map.png")]
        out: PathBuf,
        #[arg(long, default_value_t = 1600)]
        width: u32,
        #[arg(long, default_value_t = 1000)]
        height: u32,
        /// Camera target as world x,y[,z] (defaults to the map centre, on the ground).
        #[arg(long, value_delimiter = ',')]
        at: Option<Vec<f32>>,
        /// Distance from the target; defaults to fitting the whole map.
        #[arg(long)]
        distance: Option<f32>,
        #[arg(long, default_value_t = 90.0)]
        yaw: f32,
        #[arg(long, default_value_t = 60.0)]
        pitch: f32,
        /// Terrain only (no objects).
        #[arg(long)]
        no_objects: bool,
        /// Fixed animation time for reproducible water/cloud renders.
        #[arg(long, default_value_t = 0.0)]
        time_ms: f32,
        /// Add the dynamic objects from a recorded M4 movement scenario.
        #[arg(long)]
        scenario: Option<PathBuf>,
        #[arg(long, default_value_t = 300)]
        sim_frame: u32,
    },
    /// Report how much of the mounted data ironhour understands (Markdown).
    Coverage {
        /// Also write the report to this file.
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Load the game's string table; look up labels, or print a summary.
    Strings {
        /// Labels to look up (case-insensitive).
        labels: Vec<String>,
        /// A map's folder, e.g. "Maps\Tournament Desert", to add its map.str.
        #[arg(long)]
        map: Option<String>,
    },
    /// Parse and check INI files: by default exactly the files the game loads, in load
    /// order, plus every per-map override file.
    Scan {
        /// Scan every *.ini under these folders instead of following the load order.
        dirs: Vec<String>,
        /// Also print the most used module class names.
        #[arg(long)]
        modules: bool,
        /// Also print how many fields use each C++ value parser.
        #[arg(long)]
        parsers: bool,
    },
}

fn mount(cli: &Cli) -> Result<Vfs> {
    let installs = Installs::locate();
    if installs.zero_hour.is_none() {
        bail!(
            "Zero Hour install not found. Set {} (and {} for base Generals).",
            ih_vfs::install::ENV_ZERO_HOUR,
            ih_vfs::install::ENV_GENERALS
        );
    }
    let profile = match &cli.profile {
        Some(p) => ModProfile::load(p)?,
        None => ModProfile::stock(),
    };
    let vfs = Vfs::for_game(&installs, &profile)?;
    for w in vfs.warnings() {
        eprintln!("warning: {}", w.0);
    }
    Ok(vfs)
}

/// Splits "dir\mask" into ("dir", "mask"). A pattern without wildcards is a folder.
fn split_pattern(pattern: &str) -> (String, String) {
    match pattern.rfind(['\\', '/']) {
        Some(i) if pattern[i + 1..].contains(['*', '?']) => (pattern[..i].to_string(), pattern[i + 1..].to_string()),
        _ if pattern.contains(['*', '?']) => (String::new(), pattern.to_string()),
        _ => (pattern.to_string(), "*".to_string()),
    }
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    match &cli.cmd {
        Cmd::NavCheck { name, radius, from, to } => {
            let vfs = mount(&cli)?;
            let query = match from.as_ref().zip(to.as_ref()) {
                Some((a, b)) if a.len() == 2 && b.len() == 2 => Some(([a[0], a[1]], [b[0], b[1]])),
                Some(_) => bail!("from and to must each be X,Y"),
                None => None,
            };
            nav_check::run(&vfs, &Installs::locate().language, name, *radius, query)?;
        }
        Cmd::Installs => {
            let i = Installs::locate();
            println!("Zero Hour: {}", i.zero_hour.as_ref().map_or("not found".into(), |p| p.display().to_string()));
            println!("Generals:  {}", i.generals.as_ref().map_or("not found".into(), |p| p.display().to_string()));
        }
        Cmd::Archives => {
            let vfs = mount(&cli)?;
            for (i, m) in vfs.archives().iter().enumerate() {
                println!(
                    "{:3} {} {:6} files  {}",
                    i,
                    if m.overwrite { "mod " } else { "    " },
                    m.archive.entries().len(),
                    m.archive.path().display()
                );
            }
            let loose = vfs.loose_root().map_or(0, |l| l.len());
            println!(
                "{} archives, {} reachable archive files, {} loose files",
                vfs.archives().len(),
                vfs.archive_file_count(),
                loose
            );
        }
        Cmd::Ls { pattern, shallow } => {
            let vfs = mount(&cli)?;
            let (dir, mask) = split_pattern(pattern);
            let files = vfs.list(&dir, &mask, !shallow);
            for f in &files {
                println!("{f}");
            }
            eprintln!("{} files", files.len());
        }
        Cmd::AudioDeviceCheck => {
            let vfs = mount(&cli)?;
            let language = Installs::locate().language;
            let defs = ih_ini::definitions::Definitions::load(&vfs, &language);
            let mut audio = ih_audio::Audio::new(ih_audio::Catalog::load(&defs, &language))?;
            anyhow::ensure!(audio.play_ui(&vfs, "GUIClick")?, "GUI click was culled");
            std::thread::sleep(std::time::Duration::from_millis(500));
            println!("native output opened; GUIClick submitted successfully");
        }
        Cmd::AudioRender { name, out, seconds } => {
            anyhow::ensure!((1..=60).contains(seconds), "duration must be 1..60 seconds");
            let vfs = mount(&cli)?;
            let language = Installs::locate().language;
            let defs = ih_ini::definitions::Definitions::load(&vfs, &language);
            let catalog = ih_audio::Catalog::load(&defs, &language);
            let mut audio = ih_audio::Audio::offline(catalog);
            let streaming = if audio.catalog.music.contains_key(name) {
                audio.request_music(&vfs, name, false, false)?;
                true
            } else if audio.catalog.dialog.contains_key(name) {
                audio.request_dialog(name, 5, false, std::time::Duration::ZERO, std::time::Duration::from_secs(60));
                true
            } else {
                audio.play_world(&vfs, name, [0.0; 3])?;
                false
            };
            let mut samples = vec![];
            for i in 0..(*seconds as usize * 48000).div_ceil(128) {
                // Give streaming decode workers time to fill their bounded buffers.
                if streaming {
                    std::thread::sleep(std::time::Duration::from_millis(3));
                }
                samples
                    .extend(audio.render_buffer(&vfs, std::time::Duration::from_secs_f64(i as f64 * 128.0 / 48000.0))?);
            }
            let peak = samples.iter().fold(0.0f32, |a, b| a.max(b.abs()));
            anyhow::ensure!(peak > 0.00001, "audio render was silent");
            ih_audio::offline::write_wav(out, &samples)?;
            println!("{name}: {} stereo frames, peak {peak:.4}, {}", samples.len() / 2, out.display());
        }
        Cmd::MusicCheck { names } => {
            let vfs = mount(&cli)?;
            let language = Installs::locate().language;
            let defs = ih_ini::definitions::Definitions::load(&vfs, &language);
            let catalog = ih_audio::Catalog::load(&defs, &language);
            let names = if names.is_empty() { vec!["Shell".to_string()] } else { names.clone() };
            let (mut missing, mut failed) = (0, 0);
            for name in &names {
                match catalog.music_data(&vfs, name) {
                    Ok(stream) => {
                        println!("{name}: {:.3}s, streaming decoder ready", stream.duration().as_secs_f64())
                    }
                    // Placeholders such as stock's `NoFilename` track: silence in the game.
                    Err(e) if e.is::<ih_audio::MissingClip>() => {
                        missing += 1;
                        println!("{name}: not in the game data: {e:#}");
                    }
                    Err(e) => {
                        failed += 1;
                        eprintln!("{name}: {e:#}");
                    }
                }
            }
            println!(
                "{} music streams probed: {missing} not in the game data, {failed} failures; no output device opened",
                names.len()
            );
            anyhow::ensure!(failed == 0, "music check failed");
        }
        Cmd::AudioCheck { names, fx, eva_side } => {
            let vfs = mount(&cli)?;
            let language = Installs::locate().language;
            let defs = ih_ini::definitions::Definitions::load(&vfs, &language);
            let catalog = ih_audio::Catalog::load(&defs, &language);
            let fx_names: Vec<String> = if let Some(side) = eva_side {
                let mut sounds = vec![];
                for name in names {
                    let info = catalog
                        .eva
                        .get(&name.to_ascii_lowercase())
                        .with_context(|| format!("unknown EVA event: {name}"))?;
                    sounds.extend(
                        info.sides
                            .get(&side.to_ascii_lowercase())
                            .with_context(|| format!("{name}: no sounds for {side}"))?
                            .clone(),
                    );
                }
                sounds
            } else if *fx {
                let mut sounds = vec![];
                for name in names {
                    sounds.extend(
                        catalog.fx_sounds.get(name).with_context(|| format!("unknown FX list: {name}"))?.clone(),
                    );
                }
                sounds
            } else {
                vec![]
            };
            let names: Vec<&str> = if *fx || eva_side.is_some() {
                fx_names.iter().map(String::as_str).collect()
            } else if names.is_empty() {
                catalog.ui_events().map(|(n, _)| n).collect()
            } else {
                names.iter().map(String::as_str).collect()
            };
            let mut checked = std::collections::BTreeSet::new();
            let (mut failed, mut missing) = (0, 0);
            for name in &names {
                if catalog.dialog.contains_key(*name) {
                    let data = catalog.dialog_data(&vfs, name)?;
                    println!("{name}: dialog {} Hz, {:.3}s", data.sample_rate, data.duration().as_secs_f64());
                    checked.insert(format!("dialog:{name}"));
                    continue;
                }
                let event = catalog.events.get(*name).with_context(|| format!("unknown audio event: {name}"))?;
                anyhow::ensure!(!event.sounds.is_empty(), "{name}: no base sounds");
                for sound in &event.sounds {
                    let result = catalog.resolve(&vfs, sound).and_then(|path| {
                        if checked.contains(&path) {
                            return Ok(());
                        }
                        let data = ih_audio::decode(&vfs, &path)?;
                        println!(
                            "{path}: {} Hz, {} frames, {:.3}s",
                            data.sample_rate,
                            data.frames.len(),
                            data.duration().as_secs_f64()
                        );
                        checked.insert(path);
                        Ok(())
                    });
                    match result {
                        // Named by the definitions but not shipped: the game plays
                        // nothing for such a pick, so it is reported, not a failure.
                        Err(e) if e.is::<ih_audio::MissingClip>() => {
                            missing += 1;
                            println!("{name}: not in the game data: {e:#}");
                        }
                        Err(e) => {
                            failed += 1;
                            eprintln!("{name}: {e:#}");
                        }
                        Ok(()) => {}
                    }
                }
            }
            println!(
                "{} audio events: {} decoded clips, {missing} clips not in the game data, {failed} failures; no output device opened",
                names.len(),
                checked.len()
            );
            anyhow::ensure!(failed == 0, "audio asset check failed");
        }
        Cmd::Which { path } => {
            let vfs = mount(&cli)?;
            let sources = vfs.all_sources(path);
            if sources.is_empty() {
                bail!("{path}: not found");
            }
            for (i, s) in sources.iter().enumerate() {
                println!("{} {}", if i == 0 { "used:      " } else { "overridden:" }, s.describe());
            }
        }
        Cmd::Extract { pattern, out } => {
            let vfs = mount(&cli)?;
            let files = if vfs.exists(pattern) {
                vec![pattern.clone()]
            } else {
                let (dir, mask) = split_pattern(pattern);
                vfs.list(&dir, &mask, true)
            };
            if files.is_empty() {
                bail!("{pattern}: no files");
            }
            let mut n = 0;
            for f in &files {
                let Some(bytes) = vfs.read(f)? else { continue };
                let dest = out.join(f.replace('\\', std::path::MAIN_SEPARATOR_STR));
                if let Some(parent) = dest.parent() {
                    std::fs::create_dir_all(parent).with_context(|| parent.display().to_string())?;
                }
                std::fs::write(&dest, bytes).with_context(|| dest.display().to_string())?;
                n += 1;
            }
            eprintln!("extracted {n} files to {}", out.display());
        }
        Cmd::Cat { path } => {
            let vfs = mount(&cli)?;
            let bytes = vfs.read(path)?.with_context(|| format!("{path}: not found"))?;
            print!("{}", String::from_utf8_lossy(&bytes));
        }
        Cmd::Strings { labels, map } => {
            let vfs = mount(&cli)?;
            let (main, from) = load_strings(&vfs, &Installs::locate().language)?;
            let map_table = match map {
                Some(m) => {
                    let p = format!("{}\\map.str", m.trim_end_matches(['\\', '/']));
                    let bytes = vfs.read(&p)?.with_context(|| format!("{p}: not found"))?;
                    Some(ih_formats::strings::parse_str(&bytes))
                }
                None => None,
            };
            if labels.is_empty() {
                let speech = main.entries.iter().filter(|e| e.speech.is_some()).count();
                println!("{from}: {} strings ({speech} with speech), language id {}", main.len(), main.language_id);
                if let Some(t) = &map_table {
                    println!("map.str: {} strings", t.len());
                }
            }
            for l in labels {
                println!("{l} = {:?}", ih_formats::strings::fetch(&main, map_table.as_ref(), l));
            }
        }
        Cmd::Coverage { out } => {
            let vfs = mount(&cli)?;
            let language = Installs::locate().language;
            let (strings, _) = load_strings(&vfs, &language)?;
            let name = match &cli.profile {
                Some(p) => ModProfile::load(p)?.name,
                None => ModProfile::stock().name,
            };
            let text = coverage::run(&vfs, &language, &name, &strings)?;
            print!("{text}");
            if let Some(path) = out {
                std::fs::write(path, &text).with_context(|| path.display().to_string())?;
            }
        }
        Cmd::Maps { name, near, uses } => maps(&mount(&cli)?, name.as_deref(), near.as_deref(), uses)?,
        Cmd::MapCheck { name } => map_check::run(&mount(&cli)?, &Installs::locate().language, name.as_deref())?,
        Cmd::DrawCheck => draw_check::run(&mount(&cli)?, &Installs::locate().language)?,
        Cmd::SimRun { scenario, trace, watch, watch_every } => sim_run::run(
            &mount(&cli)?,
            &Installs::locate().language,
            scenario,
            trace.as_deref(),
            watch.map(|id| (id, *watch_every)),
        )?,
        Cmd::MapRender {
            name,
            out,
            width,
            height,
            at,
            distance,
            yaw,
            pitch,
            no_objects,
            time_ms,
            scenario,
            sim_frame,
        } => {
            let vfs = mount(&cli)?;
            let language = Installs::locate().language;
            let t0 = std::time::Instant::now();
            let mut defs = ih_client::Definitions::load(&vfs, &language);
            let t_defs = t0.elapsed();
            let mut world = ih_client::World::load(&vfs, name)?;
            defs.load_map_overrides(&vfs, &world.path)?;
            let mut assets = ih_render::Assets::new(&vfs, &language);
            let mut renderer = ih_render::Renderer::new()?;
            let mut scene = ih_render::Scene::default();
            world.add_terrain(&mut renderer, &mut assets, &vfs, &defs, &mut scene)?;
            world.add_roads(&mut renderer, &mut assets, &defs, &mut scene);
            world.add_bridges(&mut renderer, &mut assets, &defs, &mut scene);
            world.add_water(&mut renderer, &mut assets, &defs, &mut scene);
            if !*no_objects {
                let n = world.add_objects(&mut renderer, &mut assets, &defs, &mut scene);
                eprintln!("{n} objects placed");
            }
            if let Some(path) = scenario {
                use std::sync::Arc;
                let scenario: ih_sim::scenario::Scenario = toml::from_str(&std::fs::read_to_string(path)?)?;
                let map_path = ih_client::find_map(&vfs, &scenario.map).context("scenario map is missing")?;
                if ih_vfs::path::key(&map_path) != ih_vfs::path::key(&world.path) {
                    bail!("scenario map differs from the map being rendered");
                }
                if *sim_frame > scenario.frames {
                    bail!("sim-frame exceeds scenario length");
                }
                let templates =
                    Arc::new(ih_sim::templates::Templates::for_map(&defs.data, &world.map, &vfs, &language)?);
                let mut sim = scenario.instantiate(Arc::new(world.map.clone()), templates.clone())?;
                scenario.verify_frame(&sim)?;
                for _ in 0..*sim_frame {
                    sim.step();
                    scenario.verify_frame(&sim)?;
                    if scenario.require_no_overlaps && !sim.overlaps().is_empty() {
                        bail!("simulation overlap at frame {}: {:?}", sim.frame, sim.overlaps());
                    }
                }
                if !sim.events.is_empty() {
                    bail!("simulation rejected commands: {:?}", sim.events);
                }
                let names =
                    scenario.spawn.iter().map(|s| s.template.clone()).chain(scenario.commands.iter().filter_map(|c| {
                        match &c.command {
                            ih_sim::Command::Spawn { template, .. } => Some(template.clone()),
                            _ => None,
                        }
                    }));
                let draw = ih_client::sim_draw::SimDrawables::new(
                    &mut renderer,
                    &mut assets,
                    &templates,
                    names,
                    &world.condition_flags(),
                    scene.instances.len(),
                );
                let mut draw = draw;
                draw.update(&renderer, &mut scene, &sim, 1.0, *sim_frame as f32 * 1000.0 / 30.0, &[1]);
                eprintln!("simulation frame {}: {:016x}", sim.frame, sim.state_hash());
            }
            let t_build = t0.elapsed();
            let (lo, hi) = world.playable_bounds();
            let center = match at {
                Some(v) if v.len() >= 2 => glam::Vec2::new(v[0], v[1]),
                _ => (glam::Vec2::from(lo) + glam::Vec2::from(hi)) * 0.5,
            };
            // An optional third value is the height to aim at (default: the ground).
            let target = center.extend(
                at.as_ref().and_then(|v| v.get(2).copied()).unwrap_or_else(|| world.ground_height(center.x, center.y)),
            );
            let fov_y = 50f32.to_radians();
            let dist = distance.unwrap_or_else(|| {
                let extent = (glam::Vec2::from(hi) - glam::Vec2::from(lo)).length() * 0.5;
                extent / (fov_y * 0.5).tan()
            });
            let (yr, pr) = (yaw.to_radians(), pitch.to_radians());
            let dir = glam::Vec3::new(-pr.cos() * yr.cos(), -pr.cos() * yr.sin(), pr.sin());
            let camera = ih_render::Camera {
                eye: target + dir * dist,
                target,
                fov_y,
                near: (dist * 0.01).max(1.0),
                far: dist * 4.0,
            };
            let rgba = renderer.render_scene(
                &scene,
                &camera,
                &world.object_lights(),
                (*width, *height),
                [0.0, 0.0, 0.0, 1.0],
                *time_ms,
            );
            write_png(out, *width, *height, &rgba)?;
            for w in world.warnings.iter().chain(&assets.warnings) {
                eprintln!("warning: {w}");
            }
            eprintln!(
                "{} INI files in {:.2?}; scene built in {:.2?}; on {}",
                defs.files,
                t_defs,
                t_build - t_defs,
                renderer.adapter_name
            );
            println!("wrote {}", out.display());
        }
        Cmd::Models { name } => models(&mount(&cli)?, name.as_deref())?,
        Cmd::Wnd { name } => wnd(&mount(&cli)?, name.as_deref())?,
        Cmd::SkirmishScripts { map, faction, difficulty, frames, dump, opponent, require_result } => {
            use ih_sim::script_engine::{Difficulty, ScriptEngine, SkirmishPlayer, skirmish_sides};
            let vfs = mount(&cli)?;
            let language = Installs::locate().language;
            let defs = ih_ini::definitions::Definitions::load(&vfs, &language);
            let path = find_map(&vfs, map).with_context(|| format!("{map}: no such map"))?;
            let parsed = ih_formats::map::Map::parse(&vfs.read(&path)?.context("map")?)?;
            let scb = vfs
                .read(r"Data\Scripts\SkirmishScripts.scb")?
                .map(|b| ih_formats::scripts::parse_scb(&b))
                .transpose()?;
            let side_of = |f: &str| -> Option<String> {
                defs.get("PlayerTemplate", f).and_then(|b| {
                    b.fields().filter(|x| x.name == "Side").last().and_then(|x| x.values().first().cloned())
                })
            };
            let ai_side = side_of(faction).with_context(|| format!("{faction}: no such PlayerTemplate"))?;
            let difficulty = match difficulty.to_ascii_lowercase().as_str() {
                "easy" => Difficulty::Easy,
                "hard" => Difficulty::Hard,
                _ => Difficulty::Normal,
            };
            let players_list = ih_sim::map_objects::players(&parsed);
            let civilian = players_list.iter().position(|p| p == "PlyrCivilian").unwrap_or(1) as u32;
            let base = players_list.len() as u32;
            let players = [
                SkirmishPlayer {
                    player: base,
                    side: side_of(opponent.as_deref().unwrap_or("FactionAmerica"))
                        .context("invalid opponent faction")?,
                    start: 0,
                    ai: opponent.as_ref().map(|_| difficulty),
                    name: "player0".into(),
                },
                SkirmishPlayer {
                    player: base + 1,
                    side: ai_side.clone(),
                    start: 1,
                    ai: Some(difficulty),
                    name: "player1".into(),
                },
            ];
            let sides = skirmish_sides(&parsed, scb.as_ref(), &players, &side_of, civilian);
            if *dump {
                println!("{sides:#?}");
                if let Some(scb) = &scb {
                    for team in &scb.teams {
                        println!("SCB_TEAM {team:?}");
                    }
                }
            }
            let summary: Vec<String> = sides
                .iter()
                .map(|s| {
                    format!(
                        "player {}: {} scripts, {} groups",
                        s.player,
                        s.scripts.len() + s.groups.iter().map(|g| g.scripts.len()).sum::<usize>(),
                        s.groups.len()
                    )
                })
                .collect();
            println!("{path}: AI {faction} ({ai_side}) at {difficulty:?}; {summary:?}");
            let templates =
                std::sync::Arc::new(ih_sim::templates::Templates::for_map(&defs, &parsed, &vfs, &language)?);
            let mut sim = ih_sim::Simulation::new(std::sync::Arc::new(parsed), templates, 1);
            sim.load_map_objects()?;
            sim.spawn_skirmish_armies(&defs, &players, 10000)?;
            sim.configure_match(players.iter().map(|p| (p.player, None)));
            let mut engine = ScriptEngine::new(sides).with_players(players.to_vec());
            engine.configure_teams(&sim.map, scb.as_ref(), &side_of);
            sim.start_scripts(engine);
            sim.configure_script_bases(&defs);
            let mut refused = std::collections::BTreeMap::<String, u32>::new();
            for _ in 0..*frames {
                sim.step();
                for event in sim.events.drain(..).filter(|e| e.starts_with("AI player")) {
                    *refused.entry(event).or_default() += 1;
                }
                if sim.frame.is_multiple_of(1800) {
                    println!(
                        "progress frame {}: units {}, money {:?}",
                        sim.frame,
                        sim.objects.values().filter(|o| !o.dead && players.iter().any(|p| p.player == o.owner)).count(),
                        players.iter().map(|p| (p.player, sim.money(p.player))).collect::<Vec<_>>()
                    );
                }
                if sim.match_state.as_ref().is_some_and(|state| state.result.is_some()) {
                    break;
                }
            }
            let e = sim.script_engine.as_ref().unwrap();
            for player in &players {
                let owned: Vec<_> = sim
                    .objects
                    .values()
                    .filter(|o| o.owner == player.player && !o.dead)
                    .map(|o| (&o.template, o.construction))
                    .collect();
                println!("player {}: ${}; objects {owned:?}", player.player, sim.money(player.player));
            }
            for (player, base) in &e.bases {
                println!(
                    "AI base {player}: {} entries, {} built/constructing, {} priority; enabled {}",
                    base.buildings.len(),
                    base.buildings.iter().filter(|b| b.object.is_some()).count(),
                    base.buildings.iter().filter(|b| b.priority && b.object.is_none()).count(),
                    base.enabled
                );
                for b in base.buildings.iter().filter(|b| b.priority && b.object.is_none()) {
                    let builders: Vec<_> = sim
                        .objects
                        .values()
                        .filter(|o| o.owner == *player && o.dozer.is_some())
                        .map(|o| {
                            (
                                o.id,
                                o.position,
                                sim.grid.ground_kind((o.position[0] / 10.0) as i32, (o.position[1] / 10.0) as i32),
                                sim.grid.ground_kind((b.position[0] / 10.0) as i32, (b.position[1] / 10.0) as i32),
                                sim.can_make_unit(o.id, &b.template),
                                sim.location_legal_to_build(&b.template, b.position, b.angle, Some(o.id)),
                            )
                        })
                        .collect();
                    println!("pending {} at {:?}: {builders:?}", b.template, b.position);
                }
                for o in sim.objects.values().filter(|o| o.owner == *player && !o.dead && o.dozer.is_some()) {
                    let d = o.dozer.as_ref().unwrap();
                    println!(
                        "builder {} ({}) at {:?}: {:?}, {:?}, tasks {:?}, docks {:?}, goal {:?}, action {:?}, truck {:?}",
                        o.id,
                        o.template,
                        o.position,
                        o.ai.state,
                        d.primary,
                        d.tasks.iter().map(|t| t.target).collect::<Vec<_>>(),
                        d.tasks[0].dock,
                        d.goal_position,
                        d.action,
                        o.truck.as_ref().map(|t| t.force_wanting)
                    );
                }
            }
            let active: usize = e
                .sides
                .iter()
                .map(|s| {
                    s.scripts
                        .iter()
                        .chain(s.groups.iter().filter(|g| g.active).flat_map(|g| g.scripts.iter()))
                        .filter(|x| x.active)
                        .count()
                })
                .sum();
            println!(
                "after {} frames: {} counters, {} flags ({} set), {active} active scripts",
                sim.frame,
                e.counters.len(),
                e.flags.len(),
                e.flags.values().filter(|f| **f).count()
            );
            let mut u: Vec<(&String, &u64)> = e.unhandled.iter().collect();
            u.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
            println!("{} unported conditions and actions met:", u.len());
            for (n, c) in u {
                println!("  {n}: {c}");
            }
            for o in sim.objects.values().filter(|o| !o.dead && o.target.is_some() && o.speed.abs() < 0.02) {
                println!(
                    "halted {} ({}, player {}) at {:?}: {:?} to {:?}, blocked by {:?} for {} frames",
                    o.id, o.template, o.owner, o.position, o.ai.state, o.target, o.blocked_by, o.blocked_frames
                );
            }
            for (event, count) in &refused {
                println!("refused {count}x: {event}");
            }
            println!("match result: {:?}", sim.match_state.as_ref().and_then(|state| state.result.as_ref()));
            anyhow::ensure!(
                !*require_result || sim.match_state.as_ref().is_some_and(|state| state.result.is_some()),
                "no result within {frames} frames"
            );
        }
        Cmd::Scripts { source, all } => scripts(&mount(&cli)?, source.as_deref(), *all)?,
        Cmd::Shell { clicks, out, width, height } => {
            let vfs = mount(&cli)?;
            let language = Installs::locate().language;
            let defs = ih_ini::definitions::Definitions::load(&vfs, &language);
            let (strings, _) = load_strings(&vfs, &language)?;
            let strings = std::rc::Rc::new(strings);
            let cache = vfs.read("Maps\\MapCache.ini")?;
            let data = ih_ui::shell::ShellData::load(&defs, cache.as_deref());
            let loader_vfs = mount(&cli)?;
            let loader = Box::new(move |name: &str| {
                let path = format!("Window\\{}", name.replace('/', "\\"));
                loader_vfs.read(&path).ok().flatten().and_then(|b| ih_formats::wnd::parse(&b).ok())
            });
            let st = strings.clone();
            let mut shell = ih_ui::shell::Shell::new(
                [*width as i32, *height as i32],
                data,
                loader,
                Box::new(move |l| st.text(l).map_or_else(|| format!("MISSING: '{l}'"), str::to_string)),
            );
            println!(
                "{} sides, {} colours, {} cash choices, {} maps; screen {:?}",
                shell.data.sides.len(),
                shell.data.colors.len(),
                shell.data.cash.len(),
                shell.data.maps.len(),
                shell.top()
            );
            for c in clicks {
                if shell.ui.find(c).is_none() {
                    println!("  {c}: no such window");
                    continue;
                }
                let events = shell.click(c);
                println!("  {c} -> screen {:?}, events {:?}", shell.top(), events);
            }
            if !shell.missing.is_empty() {
                println!("  screens not available: {:?}", shell.missing);
            }
            if let Some(out) = out {
                let st = strings.clone();
                let fallback = Installs::locate().zero_hour.clone();
                let mut res = ih_ui::draw::Resources {
                    images: ih_ui::draw::mapped_images(&defs),
                    headers: ih_ui::draw::header_templates(&defs),
                    strings: Box::new(move |l| st.text(l).map_or_else(|| format!("MISSING: '{l}'"), str::to_string)),
                    fonts: ih_ui::text::Fonts::new(ih_ui::text::system_font_source(fallback)),
                    default_font: ih_ui::text::FontSpec { name: "Times New Roman".into(), points: 14, bold: false },
                };
                let list = shell.ui.draw_list(&mut res);
                draw_ui_png(&vfs, &language, &mut res, &list, out, *width, *height)?;
            }
        }
        Cmd::UiRender { name, out, width, height } => {
            let vfs = mount(&cli)?;
            let language = Installs::locate().language;
            let defs = ih_ini::definitions::Definitions::load(&vfs, &language);
            let (strings, _) = load_strings(&vfs, &language)?;
            let fallback = Installs::locate().zero_hour.clone();
            let mut res = ih_ui::draw::Resources {
                images: ih_ui::draw::mapped_images(&defs),
                headers: ih_ui::draw::header_templates(&defs),
                strings: Box::new(move |l| strings.text(l).map_or_else(|| format!("MISSING: '{l}'"), str::to_string)),
                fonts: ih_ui::text::Fonts::new(ih_ui::text::system_font_source(fallback)),
                default_font: ih_ui::text::FontSpec { name: "Times New Roman".into(), points: 14, bold: false },
            };
            let path = if name.to_ascii_lowercase().starts_with("window\\") {
                name.clone()
            } else {
                format!("Window\\{name}")
            };
            let bytes = vfs.read(&path)?.with_context(|| format!("{path}: not found"))?;
            let layout = ih_formats::wnd::parse(&bytes)?;
            let mut ui = ih_ui::WindowManager::new([*width as i32, *height as i32]);
            ui.load(&layout);
            let list = ui.draw_list(&mut res);
            let images = &res.images;
            let known = images.len();
            let quads_len = draw_ui_png(&vfs, &language, &mut res, &list, out, *width, *height)?;
            let images_drawn = list.iter().filter(|c| matches!(c, ih_ui::draw::DrawCmd::Image { .. })).count();
            println!(
                "{} windows, {quads_len} quads ({images_drawn} images), {known} mapped images known; wrote {}",
                ui.windows.len(),
                out.display()
            );
        }
        Cmd::Sheet { names, out, cell, columns, yaw, pitch, hide } => {
            let vfs = mount(&cli)?;
            let language = Installs::locate().language;
            let mut assets = ih_render::Assets::new(&vfs, &language);
            let mut renderer = ih_render::Renderer::new()?;
            let cols = (*columns).max(1);
            let rows = (names.len() as u32).div_ceil(cols).max(1);
            let (w, h) = (cell * cols, cell * rows);
            let mut sheet: Vec<u8> = std::iter::repeat_n([46u8, 51, 56, 255], (w * h) as usize).flatten().collect();
            for (i, spec) in names.iter().enumerate() {
                let (name, color) = match spec.split_once(':') {
                    Some((n, c)) => (n, u32::from_str_radix(c, 16).ok()),
                    None => (spec.as_str(), Some(0x1e5aff)),
                };
                let opts = ih_render::BuildOptions { house_color: color, hide: hide.clone() };
                let model = match ih_render::build(&mut assets, name, &opts) {
                    Ok(m) => m,
                    Err(e) => {
                        eprintln!("{name}: {e}");
                        continue;
                    }
                };
                let bones = match &model.hierarchy {
                    Some(hier) => ih_render::pose::base_pose(hier, glam::Mat4::IDENTITY),
                    None => vec![glam::Mat4::IDENTITY],
                };
                let Some((lo, hi)) = ih_render::bounds(&model, &bones) else { continue };
                let camera = ih_render::framing_camera(lo, hi, *yaw, *pitch);
                let rgba = renderer.render(
                    &mut assets,
                    &model,
                    &bones,
                    &camera,
                    &ih_render::Lights::afternoon(),
                    (*cell, *cell),
                    [0.18, 0.2, 0.22, 1.0],
                    0.0,
                );
                let (cx, cy) = (i as u32 % cols * cell, i as u32 / cols * cell);
                for y in 0..*cell {
                    let src = (y * cell * 4) as usize;
                    let dst = (((cy + y) * w + cx) * 4) as usize;
                    sheet[dst..dst + (cell * 4) as usize].copy_from_slice(&rgba[src..src + (cell * 4) as usize]);
                }
                println!("{:2}: {name} ({} batches)", i + 1, model.batches.len());
            }
            write_png(out, w, h, &sheet)?;
            for warn in &assets.warnings {
                eprintln!("warning: {warn}");
            }
            println!("wrote {}", out.display());
        }
        Cmd::Render { name, out, anim, frame, size, yaw, pitch, house, hide } => {
            let vfs = mount(&cli)?;
            let language = Installs::locate().language;
            let mut assets = ih_render::Assets::new(&vfs, &language);
            let opts = ih_render::BuildOptions {
                house_color: Some(u32::from_str_radix(house, 16).context("--house must be RRGGBB hex")?),
                hide: hide.clone(),
            };
            let model = ih_render::build(&mut assets, name, &opts)?;
            let root = glam::Mat4::IDENTITY;
            let bones = match (&model.hierarchy, anim) {
                (Some(h), Some(a)) => {
                    let a = assets.animation(a).with_context(|| format!("animation {a} not found"))?;
                    ih_render::pose::animated_pose(h, &a, *frame, root).0
                }
                (Some(h), None) => ih_render::pose::base_pose(h, root),
                (None, _) => vec![root],
            };
            let (lo, hi) = ih_render::bounds(&model, &bones).context("model has no visible geometry")?;
            let camera = ih_render::framing_camera(lo, hi, *yaw, *pitch);
            let mut renderer = ih_render::Renderer::new()?;
            let rgba = renderer.render(
                &mut assets,
                &model,
                &bones,
                &camera,
                &ih_render::Lights::afternoon(),
                (*size, *size),
                [0.18, 0.2, 0.22, 1.0],
                *frame * 1000.0 / 30.0,
            );
            write_png(out, *size, *size, &rgba)?;
            for w in &assets.warnings {
                eprintln!("warning: {w}");
            }
            println!(
                "{name}: {} batches, {} bones, on {}; wrote {}",
                model.batches.len(),
                bones.len(),
                renderer.adapter_name,
                out.display()
            );
        }
        Cmd::Textures { name, out } => {
            let vfs = mount(&cli)?;
            let language = Installs::locate().language;
            match name {
                Some(n) => {
                    let (path, img) = load_texture(&vfs, &language, n)?.with_context(|| format!("{n}: not found"))?;
                    let translucent = img.rgba().as_chunks::<4>().0.iter().filter(|p| p[3] < 255).count();
                    println!(
                        "{path}: {}x{}, {} mip levels, alpha: {} ({translucent} of {} pixels below 255)",
                        img.width,
                        img.height,
                        img.levels.len(),
                        img.has_alpha,
                        img.width * img.height
                    );
                    if let Some(out) = out {
                        // Colour (alpha forced opaque) and the alpha channel as grey, side by side.
                        let (w, h) = (img.width, img.height);
                        let mut both = vec![0u8; (w * 2 * h * 4) as usize];
                        for y in 0..h {
                            for x in 0..w {
                                let s = ((y * w + x) * 4) as usize;
                                let p = &img.rgba()[s..s + 4];
                                let d = ((y * w * 2 + x) * 4) as usize;
                                both[d..d + 4].copy_from_slice(&[p[0], p[1], p[2], 255]);
                                let d = ((y * w * 2 + w + x) * 4) as usize;
                                both[d..d + 4].copy_from_slice(&[p[3], p[3], p[3], 255]);
                            }
                        }
                        write_png(out, w * 2, h, &both)?;
                        println!("wrote {} (colour | alpha)", out.display());
                    }
                }
                None => {
                    let mut files = vfs.list("Art\\Textures", "*.dds", true);
                    files.extend(vfs.list("Art\\Textures", "*.tga", true));
                    let mut bad = 0;
                    for f in &files {
                        let Some(b) = vfs.read(f)? else { continue };
                        if let Err(e) = ih_formats::texture::decode(&b) {
                            bad += 1;
                            if bad <= 20 {
                                println!("{f}: {e}");
                            }
                        }
                    }
                    println!("{} textures, {bad} failed to decode", files.len());
                }
            }
        }
        Cmd::LoadOrder => {
            use ih_ini::load_order::{BEFORE_MODS, STARTUP, plan};
            let vfs = mount(&cli)?;
            let (files, missing) = plan(&vfs, &Installs::locate().language, STARTUP);
            for (i, p) in files.iter().enumerate() {
                let mods =
                    if STARTUP[..BEFORE_MODS].iter().any(|s| std::ptr::eq(s, p.step)) { " (before -mod)" } else { "" };
                let from = vfs.resolve(&p.path).map(|s| s.describe()).unwrap_or_default();
                println!("{:4} {:<24} {}{mods}\n       {from}", i + 1, p.step.subsystem, p.path);
            }
            for m in &missing {
                println!("MISSING {:?} ({})", m.source, m.cpp);
            }
        }
        Cmd::Scan { dirs, modules, parsers } => {
            scan(&mount(&cli)?, &Installs::locate().language, dirs, *modules, *parsers)?
        }
    }
    Ok(())
}

/// Finds and decodes a texture the way the game does (`W3DFileSystem.cpp`,
/// `textureloader.cpp`): the `.dds` of the same name first, then the `.tga`, each
/// looked up in `Data\<language>\Art\Textures\` and then `Art\Textures\`.
fn load_texture(vfs: &Vfs, language: &str, name: &str) -> Result<Option<(String, ih_formats::texture::Image)>> {
    let base = name.rsplit_once('.').map_or(name, |(b, _)| b);
    for ext in ["dds", "tga"] {
        for dir in [format!("Data\\{language}\\Art\\Textures\\"), "Art\\Textures\\".to_string()] {
            let path = format!("{dir}{base}.{ext}");
            if let Some(bytes) = vfs.read(&path)? {
                return Ok(Some((path, ih_formats::texture::decode(&bytes)?)));
            }
        }
    }
    Ok(None)
}

fn write_png(path: &std::path::Path, w: u32, h: u32, rgba: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let file = std::io::BufWriter::new(std::fs::File::create(path).with_context(|| path.display().to_string())?);
    let mut enc = png::Encoder::new(file, w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header()?.write_image_data(rgba)?;
    Ok(())
}

/// Finds a map by path or by name (`Maps\<name>\<name>.map`).
fn find_map(vfs: &Vfs, name: &str) -> Option<String> {
    if vfs.exists(name) {
        return Some(name.to_string());
    }
    let path = format!("Maps\\{name}\\{name}.map");
    if vfs.exists(&path) {
        return Some(path);
    }
    let lower = name.to_ascii_lowercase();
    vfs.list("Maps", "*.map", true).into_iter().find(|p| p.to_ascii_lowercase().contains(&lower))
}

fn maps(vfs: &Vfs, name: Option<&str>, near: Option<&[f32]>, uses: &[String]) -> Result<()> {
    use ih_formats::map::Map;
    if let Some(name) = name {
        let path = find_map(vfs, name).with_context(|| format!("{name}: no such map"))?;
        let bytes = vfs.read(&path)?.context("unreadable")?;
        let map = Map::parse(&bytes).with_context(|| path.clone())?;
        if let Some(&[x, y, r]) = near {
            for o in &map.objects {
                let (dx, dy) = (o.position[0] - x, o.position[1] - y);
                if dx * dx + dy * dy <= r * r {
                    println!(
                        "{:8.1} {:8.1} {:6.1} {:6.2} {:#x} {}",
                        o.position[0], o.position[1], o.position[2], o.angle, o.flags, o.name
                    );
                }
            }
            return Ok(());
        }
        println!("{path}");
        println!("  size {}x{}, border {}, boundaries {:?}", map.width, map.height, map.border, map.boundaries);
        for c in &map.chunks {
            println!("  chunk {} v{} ({} bytes)", c.label, c.version, c.size);
        }
        if let Some(t) = &map.tiles {
            println!(
                "  tiles: {} bitmap tiles, {} blends, {} cliff infos, {} edge tiles",
                t.num_bitmap_tiles,
                t.blended.len(),
                t.cliff_info.len(),
                t.num_edge_tiles
            );
            for c in &t.texture_classes {
                println!("    class {} first {} tiles {} width {}", c.name, c.first_tile, c.num_tiles, c.width);
            }
        }
        if let Some(l) = &map.lighting {
            let cur = l.current();
            println!("  time of day {}: terrain {:?}", l.time_of_day, cur.terrain[0]);
        }
        let water = map.triggers.iter().filter(|t| t.is_water).count();
        println!("  {} polygon triggers ({} water)", map.triggers.len(), water);
        let mut counts: std::collections::BTreeMap<&str, usize> = Default::default();
        for o in &map.objects {
            *counts.entry(&o.name).or_default() += 1;
        }
        println!("  {} objects, {} kinds", map.objects.len(), counts.len());
        let mut top: Vec<_> = counts.into_iter().collect();
        top.sort_by_key(|e| std::cmp::Reverse(e.1));
        for (n, c) in top.iter().take(15) {
            println!("    {c:5} {n}");
        }
        for w in &map.warnings {
            println!("  warning: {w}");
        }
        return Ok(());
    }
    let files = vfs.list("Maps", "*.map", true);
    let (mut ok, mut failed, mut objects, mut warned) = (0, 0, 0, 0);
    let mut versions: std::collections::BTreeMap<String, usize> = Default::default();
    for f in &files {
        let Some(bytes) = vfs.read(f)? else { continue };
        match Map::parse(&bytes) {
            Ok(m) => {
                ok += 1;
                objects += m.objects.len();
                if !uses.is_empty() {
                    let mut found: std::collections::BTreeMap<&str, usize> = Default::default();
                    for o in &m.objects {
                        let lower = o.name.to_ascii_lowercase();
                        if uses.iter().any(|u| lower.contains(&u.to_ascii_lowercase())) {
                            *found.entry(&o.name).or_default() += 1;
                        }
                    }
                    if !found.is_empty() {
                        println!("{f}: {found:?}");
                    }
                }
                for c in &m.chunks {
                    *versions.entry(format!("{} v{}", c.label, c.version)).or_default() += 1;
                }
                if !m.warnings.is_empty() {
                    warned += 1;
                    println!("{f}: {}", m.warnings.join("; "));
                }
            }
            Err(e) => {
                failed += 1;
                println!("{f}: FAILED: {e}");
            }
        }
    }
    println!("chunk versions:");
    for (k, v) in &versions {
        println!("  {v:5} {k}");
    }
    println!("{} maps: {ok} read, {failed} failed, {warned} with warnings, {objects} objects", files.len());
    Ok(())
}

/// Draws a UI draw list offscreen to a PNG; returns the quad count.
fn draw_ui_png(
    vfs: &Vfs,
    language: &str,
    res: &mut ih_ui::draw::Resources,
    list: &[ih_ui::draw::DrawCmd],
    out: &std::path::Path,
    width: u32,
    height: u32,
) -> Result<usize> {
    let quads: Vec<ih_render::ui::UiQuad> = list
        .iter()
        .map(|c| match c {
            ih_ui::draw::DrawCmd::Image { texture, uv, rect, color } => ih_render::ui::UiQuad {
                texture: Some(texture.clone()),
                rect: *rect,
                uv: *uv,
                color: color.map(|c| f32::from(c) / 255.0),
            },
            ih_ui::draw::DrawCmd::Fill { rect, color } => ih_render::ui::UiQuad {
                texture: None,
                rect: rect.map(|v| v as f32),
                uv: [[0.0; 2]; 4],
                color: color.map(|c| f32::from(c) / 255.0),
            },
        })
        .collect();
    let mut assets = ih_render::Assets::new(vfs, language);
    let mut r = ih_render::Renderer::new()?;
    let size = res.fonts.atlas_size;
    r.set_texture_rgba(ih_ui::text::ATLAS, size, size, res.fonts.atlas.clone());
    let rgba = r.render_ui(&mut assets, &quads, (width, height));
    write_png(out, width, height, &rgba)?;
    for w in assets.warnings.iter().take(10) {
        println!("  warning: {w}");
    }
    Ok(quads.len())
}

fn scripts(vfs: &Vfs, source: Option<&str>, all: bool) -> Result<()> {
    use ih_formats::scripts::{Call, ScriptList};
    use std::collections::BTreeMap;
    let mut sources: Vec<(String, Vec<ScriptList>)> = vec![];
    let scbs = [r"Data\Scripts\SkirmishScripts.scb", r"Data\Scripts\MultiplayerScripts.scb"];
    let wanted = |p: &str| source.is_none_or(|s| p.to_ascii_lowercase().contains(&s.to_ascii_lowercase()));
    let mut errors = 0;
    for p in scbs.iter().filter(|p| wanted(p)) {
        let Some(b) = vfs.read(p)? else { continue };
        match ih_formats::scripts::parse_scb(&b) {
            Ok(f) => {
                let players: Vec<String> = f
                    .players
                    .iter()
                    .map(|pl| format!("{}={}", pl.name, pl.dict.ascii("playerFaction").unwrap_or("?")))
                    .collect();
                println!("{p}: {} lists for {players:?}", f.lists.len());
                sources.push((p.to_string(), f.lists));
            }
            Err(e) => {
                errors += 1;
                println!("{p}: {e}");
            }
        }
    }
    for p in vfs.list("Maps", "*.map", true).into_iter().filter(|p| wanted(p)) {
        let Some(b) = vfs.read(&p)? else { continue };
        match ih_formats::map::Map::parse(&b) {
            Ok(m) => sources.push((p, m.scripts)),
            Err(e) => {
                errors += 1;
                println!("{p}: {e}");
            }
        }
    }
    // name -> (uses in .scb, uses in maps)
    let mut actions: BTreeMap<String, [usize; 2]> = BTreeMap::new();
    let mut conditions: BTreeMap<String, [usize; 2]> = BTreeMap::new();
    // Older chunks store only the enum index: name them from entries that store both.
    let (mut action_names, mut condition_names) = (BTreeMap::new(), BTreeMap::new());
    for s in sources.iter().flat_map(|(_, l)| l.iter().flat_map(|l| l.all())) {
        for c in s.conditions.iter().flatten() {
            if let Some(n) = &c.name {
                condition_names.entry(c.index).or_insert_with(|| n.clone());
            }
        }
        for a in s.actions.iter().chain(&s.false_actions) {
            if let Some(n) = &a.name {
                action_names.entry(a.index).or_insert_with(|| n.clone());
            }
        }
    }
    let name_of = |c: &Call, table: &BTreeMap<i32, String>| {
        c.name.clone().or_else(|| table.get(&c.index).cloned()).unwrap_or_else(|| format!("#{}", c.index))
    };
    let mut scripts_n = [0usize; 2];
    for (path, lists) in &sources {
        let k = usize::from(!path.to_ascii_lowercase().ends_with(".scb"));
        for s in lists.iter().flat_map(|l| l.all()) {
            scripts_n[k] += 1;
            for c in s.conditions.iter().flatten() {
                conditions.entry(name_of(c, &condition_names)).or_default()[k] += 1;
            }
            for a in s.actions.iter().chain(&s.false_actions) {
                actions.entry(name_of(a, &action_names)).or_default()[k] += 1;
            }
        }
    }
    println!(
        "{} sources ({} errors): {} scripts in .scb files, {} in maps; {} action types, {} condition types",
        sources.len(),
        errors,
        scripts_n[0],
        scripts_n[1],
        actions.len(),
        conditions.len()
    );
    for (what, table) in [("actions", &actions), ("conditions", &conditions)] {
        let mut v: Vec<(&String, &[usize; 2])> = table.iter().collect();
        // Skirmish scripts first, then map use.
        v.sort_by(|a, b| b.1[0].cmp(&a.1[0]).then(b.1[1].cmp(&a.1[1])).then(a.0.cmp(b.0)));
        let in_scb = v.iter().filter(|(_, c)| c[0] > 0).count();
        println!("{what}: {} used by .scb scripts, {} only by maps", in_scb, v.len() - in_scb);
        for (name, c) in v.iter().take(if all { usize::MAX } else { 15 }) {
            println!("  {name}: {} in .scb, {} in maps", c[0], c[1]);
        }
    }
    anyhow::ensure!(errors == 0, "{errors} script sources failed to parse");
    Ok(())
}

fn wnd(vfs: &Vfs, name: Option<&str>) -> Result<()> {
    use ih_formats::wnd;
    use std::collections::BTreeMap;
    if let Some(name) = name {
        let path = if name.to_ascii_lowercase().starts_with("window\\") {
            name.to_string()
        } else {
            format!("Window\\{name}")
        };
        let bytes = vfs.read(&path)?.with_context(|| format!("{path}: not found"))?;
        let l = wnd::parse(&bytes)?;
        println!("version {}, init {:?}, update {:?}, shutdown {:?}", l.version, l.init, l.update, l.shutdown);
        fn show(w: &wnd::Window, depth: usize) {
            let r = w.rect;
            println!(
                "{:indent$}{} {:?} [{} {}]-[{} {}] @{}x{} system {:?} input {:?} draw {:?} text {:?}",
                "",
                w.kind,
                w.name().unwrap_or(""),
                r.upper_left[0],
                r.upper_left[1],
                r.bottom_right[0],
                r.bottom_right[1],
                r.creation_resolution[0],
                r.creation_resolution[1],
                w.callback("SYSTEMCALLBACK"),
                w.callback("INPUTCALLBACK"),
                w.callback("DRAWCALLBACK"),
                w.text(),
                indent = depth * 2
            );
            for c in &w.children {
                show(c, depth + 1);
            }
        }
        for w in &l.windows {
            show(w, 0);
        }
        return Ok(());
    }
    let files = vfs.list("Window", "*.wnd", true);
    let (mut windows, mut errors) = (0usize, 0usize);
    // Every layout is also loaded as a live window tree (ih-ui) at 1024x768.
    let mut ui = ih_ui::WindowManager::new([1024, 768]);
    let mut unnamed = 0usize;
    let mut kinds: BTreeMap<String, usize> = BTreeMap::new();
    let mut keys: BTreeMap<String, usize> = BTreeMap::new();
    let mut callbacks: BTreeMap<(String, String), usize> = BTreeMap::new();
    for p in &files {
        let Some(bytes) = vfs.read(p)? else { continue };
        match wnd::parse(&bytes) {
            Ok(l) => {
                for (k, v) in [("LAYOUTINIT", &l.init), ("LAYOUTUPDATE", &l.update), ("LAYOUTSHUTDOWN", &l.shutdown)] {
                    if let Some(v) = v {
                        *callbacks.entry((k.to_string(), v.clone())).or_default() += 1;
                    }
                }
                ui.load(&l);
                for w in l.windows.iter().flat_map(|w| w.walk()) {
                    if w.name().is_none_or(|n| ui.find(n).is_none()) {
                        unnamed += 1;
                    }
                    windows += 1;
                    *kinds.entry(w.kind.clone()).or_default() += 1;
                    for f in &w.fields {
                        *keys.entry(f.key.clone()).or_default() += 1;
                    }
                    for k in ["SYSTEMCALLBACK", "INPUTCALLBACK", "TOOLTIPCALLBACK", "DRAWCALLBACK"] {
                        if let Some(c) = w.callback(k) {
                            *callbacks.entry((k.to_string(), c)).or_default() += 1;
                        }
                    }
                }
            }
            Err(e) => {
                errors += 1;
                println!("{p}: {e}");
            }
        }
    }
    println!("{} layouts, {windows} windows, {errors} errors", files.len());
    println!(
        "live windows {} ({} top-level); {unnamed} without a name to find them by",
        ui.windows.len(),
        ui.top.len()
    );
    println!("window types: {kinds:?}");
    println!("fields: {keys:?}");
    let mut by_kind: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for (k, name) in callbacks.keys() {
        by_kind.entry(k.as_str()).or_default().push(name.as_str());
    }
    for (k, names) in by_kind {
        println!("{k} ({}): {}", names.len(), names.join(" "));
    }
    if errors > 0 {
        anyhow::bail!("{errors} layouts failed to parse");
    }
    Ok(())
}

fn models(vfs: &Vfs, name: Option<&str>) -> Result<()> {
    use ih_formats::w3d;
    use std::collections::BTreeMap;

    if let Some(name) = name {
        let path = if name.contains(['\\', '/']) { name.to_string() } else { format!("Art\\W3D\\{name}.w3d") };
        let bytes = vfs.read(&path)?.with_context(|| format!("{path}: not found"))?;
        let f = w3d::parse(&bytes)?;
        for h in &f.hierarchies {
            println!("hierarchy {} ({} pivots)", h.name, h.pivots.len());
        }
        for h in &f.hlods {
            println!(
                "hlod {} (hierarchy {}), {} lods, {} aggregates, {} proxies",
                h.name,
                h.hierarchy,
                h.lods.len(),
                h.aggregates.len(),
                h.proxies.len()
            );
            for (i, l) in h.lods.iter().enumerate() {
                let objs: Vec<_> = l.objects.iter().map(|o| format!("{}@{}", o.name, o.bone)).collect();
                println!("  lod {i} (max size {}): {}", l.max_screen_size, objs.join(", "));
            }
        }
        for m in &f.meshes {
            let mats = m.active_materials();
            let tex: Vec<_> = mats.map(|s| s.textures.iter().map(|t| t.name.clone()).collect()).unwrap_or_default();
            println!(
                "mesh {} : {} verts, {} tris, flags {:#010x}{}, passes {}, textures {:?}",
                m.full_name(),
                m.vertices.len(),
                m.triangles.len(),
                m.attributes,
                if m.is_skin() { " (skin)" } else { "" },
                mats.map_or(0, |s| s.passes.len()),
                tex
            );
        }
        for a in &f.animations {
            println!(
                "animation {} on {}: {} frames at {} fps, {} channels{}",
                a.name,
                a.hierarchy,
                a.num_frames,
                a.frame_rate,
                a.channels.len(),
                if a.compressed { " (compressed)" } else { "" }
            );
        }
        for (id, n) in &f.others {
            println!("other {id:#06x} {n}");
        }
        return Ok(());
    }

    let files = vfs.list("Art\\W3D", "*.w3d", true);
    let (mut meshes, mut hlods, mut hiers, mut anims, mut errors) = (0, 0, 0, 0, 0);
    let mut skipped: BTreeMap<u32, u32> = BTreeMap::new();
    let mut others: BTreeMap<u32, u32> = BTreeMap::new();
    let mut compressed = 0usize;
    let mut features: BTreeMap<&str, usize> = BTreeMap::new();
    let mut mappers: BTreeMap<(u32, u32), usize> = BTreeMap::new();
    let mut mapper_examples: BTreeMap<(u32, u32), String> = BTreeMap::new();
    let mut examples: BTreeMap<&str, String> = BTreeMap::new();
    let mut objects: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut hier_names: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut wanted: Vec<(String, String)> = Vec::new(); // (object name, used by)
    let mut wanted_h: Vec<(String, String)> = Vec::new();
    for p in &files {
        let Some(bytes) = vfs.read(p)? else { continue };
        match w3d::parse(&bytes) {
            Ok(f) => {
                meshes += f.meshes.len();
                hlods += f.hlods.len();
                hiers += f.hierarchies.len();
                anims += f.animations.len();
                for (k, v) in &f.skipped {
                    *skipped.entry(*k).or_default() += v;
                }
                for (k, _) in &f.others {
                    *others.entry(*k).or_default() += 1;
                }
                for m in &f.meshes {
                    objects.insert(m.full_name().to_ascii_uppercase());
                }
                for b in &f.boxes {
                    objects.insert(b.name.to_ascii_uppercase());
                }
                for (_, n) in &f.others {
                    objects.insert(n.to_ascii_uppercase());
                }
                for m in &f.meshes {
                    let geo = m.attributes & ih_formats::w3d::mesh_flags::GEOMETRY_TYPE_MASK;
                    if geo == ih_formats::w3d::mesh_flags::GEOMETRY_TYPE_CAMERA_ALIGNED
                        || geo == ih_formats::w3d::mesh_flags::GEOMETRY_TYPE_CAMERA_ORIENTED
                    {
                        *features.entry("camera-aligned/oriented meshes").or_default() += 1;
                    }
                    if let Some(set) = m.active_materials() {
                        for v in &set.vertex_materials {
                            for (stage, shift) in [(0u32, 16u32), (1, 8)] {
                                let kind = (v.info.attributes >> shift) & 0xFF;
                                if kind != 0 {
                                    *mappers.entry((stage, kind)).or_default() += 1;
                                    mapper_examples
                                        .entry((stage, kind))
                                        .or_insert_with(|| format!("{} in {p}", m.full_name()));
                                }
                            }
                        }
                        if set.shaders.iter().any(|s| s.sec_gradient != 0) {
                            *features.entry("meshes with specular (secondary gradient)").or_default() += 1;
                        }
                        if set.textures.iter().any(|t| t.info.is_some_and(|i| i.frame_count > 1)) {
                            *features.entry("meshes with animated textures").or_default() += 1;
                        }
                        if set.passes.len() > 1 {
                            *features.entry("multi-pass meshes").or_default() += 1;
                        }
                        if set.passes.iter().any(|p| p.stages.len() > 1) {
                            *features.entry("meshes with a second texture stage").or_default() += 1;
                        }
                    }
                }
                for a in &f.animations {
                    if a.compressed {
                        compressed += 1;
                        let flavor = a.channels.first().map(|c| match c.data {
                            ih_formats::w3d::ChannelData::Dense { .. } => "adaptive-delta",
                            ih_formats::w3d::ChannelData::TimeCoded { .. } => "time-coded",
                            _ => "raw",
                        });
                        if let Some(fl) = flavor {
                            examples.entry(fl).or_insert_with(|| format!("{} ({p})", a.name));
                        }
                    }
                }
                for h in &f.hierarchies {
                    hier_names.insert(h.name.to_ascii_uppercase());
                }
                for h in &f.hlods {
                    objects.insert(h.name.to_ascii_uppercase());
                    for o in h.lods.iter().flat_map(|l| &l.objects).chain(&h.aggregates) {
                        wanted.push((o.name.to_ascii_uppercase(), format!("{p} ({})", h.name)));
                    }
                    if !h.hierarchy.is_empty() {
                        wanted_h.push((h.hierarchy.to_ascii_uppercase(), h.name.clone()));
                    }
                }
                for a in &f.animations {
                    wanted_h.push((a.hierarchy.to_ascii_uppercase(), format!("animation {}", a.name)));
                }
                for e in &f.errors {
                    errors += 1;
                    if errors <= 20 {
                        println!("{p}: {e} (object skipped)");
                    }
                }
            }
            Err(e) => {
                errors += 1;
                if errors <= 20 {
                    println!("{p}: {e}");
                }
            }
        }
    }
    println!(
        "{} files: {meshes} meshes, {hlods} HLODs, {hiers} hierarchies, {anims} animations; {errors} objects or files failed",
        files.len()
    );
    let missing: Vec<_> = wanted.iter().filter(|(n, _)| !objects.contains(n)).collect();
    let missing_h: Vec<_> = wanted_h.iter().filter(|(n, _)| !hier_names.contains(n)).collect();
    println!("HLOD sub-objects: {} references, {} not found in any file", wanted.len(), missing.len());
    for (n, by) in missing.iter().take(10) {
        println!("  {n} used by {by}");
    }
    println!("hierarchy references: {} , {} not found", wanted_h.len(), missing_h.len());
    for (n, by) in missing_h.iter().take(10) {
        println!("  {n} used by {by}");
    }
    println!("features (of {meshes} meshes): {features:?}");
    println!("texture mappers (stage, type) -> vertex materials: {mappers:?}");
    for (k, v) in &mapper_examples {
        println!("  mapper {k:?} e.g. {v}");
    }
    println!("compressed animations: {compressed}, e.g. {examples:?}");
    println!("other render objects: {others:x?}");
    println!("skipped chunk ids: {skipped:x?}");
    Ok(())
}

/// The main string table, as `GameTextManager::init` picks it: a loose
/// `Data\Generals.str` if present, otherwise `Data\<language>\Generals.csf`.
fn load_strings(vfs: &Vfs, language: &str) -> Result<(ih_formats::strings::StringTable, String)> {
    if let Some(b) = vfs.read("Data\\Generals.str")? {
        return Ok((ih_formats::strings::parse_str(&b), "Data\\Generals.str".into()));
    }
    let p = format!("Data\\{language}\\Generals.csf");
    let b = vfs.read(&p)?.with_context(|| format!("{p}: not found"))?;
    Ok((ih_formats::strings::parse_csf(&b)?, p))
}

fn scan(vfs: &Vfs, language: &str, dirs: &[String], show_modules: bool, show_parsers: bool) -> Result<()> {
    use std::collections::BTreeMap;

    let mut files = Vec::new();
    if dirs.is_empty() {
        use ih_ini::load_order::{ON_DEMAND, STARTUP, map_files, plan};
        let (startup, missing) = plan(vfs, language, STARTUP);
        for m in &missing {
            println!("missing required file: {:?} ({})", m.source, m.cpp);
        }
        let (later, _) = plan(vfs, language, ON_DEMAND);
        files.extend(startup.into_iter().chain(later).map(|p| p.path));
        files.extend(map_files(vfs));
        println!("load order: {} files, {} required files missing", files.len(), missing.len());
    } else {
        for d in dirs {
            files.extend(vfs.list(d, "*.ini", true));
        }
    }
    // Some files load twice (ShellMenuScheme); check each once.
    let mut seen = std::collections::HashSet::new();
    files.retain(|f| seen.insert(ih_vfs::path::key(f)));
    let mut kinds: BTreeMap<String, usize> = BTreeMap::new();
    let mut nested: BTreeMap<String, usize> = BTreeMap::new();
    let mut module_classes: BTreeMap<String, usize> = BTreeMap::new();
    let (mut lines, mut fields, mut problems, mut bad_files) = (0u64, 0u64, 0usize, 0usize);
    let mut report = ih_ini::validate::Report::default();
    let (mut values_ok, mut invalid_count) = (0u64, 0u64);
    let mut invalid: Vec<String> = Vec::new();
    let mut unported: BTreeMap<&'static str, u64> = BTreeMap::new();

    for f in &files {
        let Some(bytes) = vfs.read(f)? else { continue };
        let doc = ih_ini::parse(&bytes);
        report.validate_with(f, &doc, &mut |r| match ih_ini::values::parse_field(r.table, r.def, &r.field.rest) {
            Ok(_) => values_ok += 1,
            Err(ih_ini::values::ValueError::Unimplemented(p)) => *unported.entry(p).or_default() += 1,
            Err(ih_ini::values::ValueError::Invalid(msg)) => {
                if invalid.len() < 40 || std::env::var_os("IH_SCAN_ALL").is_some() {
                    invalid.push(format!(
                        "{f}: line {}: {} = {}: {msg}",
                        r.field.line,
                        r.field.name,
                        r.field.rest.trim()
                    ));
                }
                invalid_count += 1;
            }
        });
        lines += u64::from(doc.line_count);
        if !doc.diagnostics.is_empty() {
            bad_files += 1;
            for d in doc.diagnostics.iter().take(5) {
                println!("{f}: {d}");
            }
            if doc.diagnostics.len() > 5 {
                println!("{f}: ... {} more", doc.diagnostics.len() - 5);
            }
            problems += doc.diagnostics.len();
        }
        for b in &doc.blocks {
            *kinds.entry(b.kind.clone()).or_default() += 1;
            b.walk(&mut |blk, depth| {
                fields += blk.fields().count() as u64;
                if depth > 0 {
                    *nested.entry(blk.kind.clone()).or_default() += 1;
                    if matches!(blk.kind.as_str(), "Behavior" | "Body" | "Draw" | "ClientUpdate")
                        && let Some(class) = blk.args().into_iter().next()
                    {
                        *module_classes.entry(class).or_default() += 1;
                    }
                }
            });
        }
    }

    println!("\n{} files, {lines} lines, {fields} fields", files.len());
    println!("{} top-level blocks of {} kinds:", kinds.values().sum::<usize>(), kinds.len());
    let mut v: Vec<_> = kinds.into_iter().collect();
    v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    for chunk in v.chunks(4) {
        println!("  {}", chunk.iter().map(|(k, n)| format!("{k:<28}{n:>6}")).collect::<Vec<_>>().join(""));
    }
    println!("{} nested blocks of {} kinds", nested.values().sum::<usize>(), nested.len());
    println!("{} distinct module classes used", module_classes.len());
    if show_modules {
        let mut m: Vec<_> = module_classes.into_iter().collect();
        m.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        for (k, n) in m {
            println!("  {k:<40}{n:>6}");
        }
    }
    if problems == 0 {
        println!("structure: OK, no problems");
    } else {
        println!("structure: {problems} problems in {bad_files} files");
    }

    // Schema check.
    let mut by_kind: BTreeMap<String, usize> = BTreeMap::new();
    for (file, issue) in &report.issues {
        let kind = format!("{issue:?}").split([' ', '{']).next().unwrap_or("").to_string();
        let n = by_kind.entry(kind).or_default();
        *n += 1;
        if *n <= 15 || std::env::var_os("IH_SCAN_ALL").is_some() {
            println!("{file}: {issue}");
        }
    }
    if report.issues.is_empty() {
        println!("schema: OK, all {} fields known", report.fields);
    } else {
        let summary: Vec<_> = by_kind.iter().map(|(k, n)| format!("{n} {k}")).collect();
        println!("schema: {} issues in {} fields ({})", report.issues.len(), report.fields, summary.join(", "));
    }
    for line in &invalid {
        println!("{line}");
    }
    let unported_total: u64 = unported.values().sum();
    let total = values_ok + invalid_count + unported_total;
    println!(
        "values: {values_ok} parsed, {invalid_count} invalid, {unported_total} with parsers not yet ported ({:.1}% of {total} done, {} parsers left)",
        100.0 * values_ok as f64 / total.max(1) as f64,
        unported.len()
    );
    if show_parsers {
        let mut u: Vec<_> = unported.iter().collect();
        u.sort_by(|a, b| b.1.cmp(a.1));
        println!("parsers not yet ported:");
        for (p, n) in u {
            println!("  {n:>8}  {p}");
        }
    }
    if show_parsers {
        let mut v: Vec<_> = report.parser_use.iter().collect();
        v.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
        println!("{} value parsers used:", v.len());
        for (p, n) in v {
            println!("  {n:>8}  {p}");
        }
    }
    Ok(())
}
