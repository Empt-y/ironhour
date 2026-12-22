//! How aircraft die, from `JetSlowDeathBehavior.cpp` and
//! `HelicopterSlowDeathUpdate.cpp`. A jet caught on the ground blows up; in the
//! air it burns, falls (its lift gone) and blows up shortly after it hits. A
//! helicopter spirals down spinning, throws its rotor, lies where it lands and
//! then blows up, leaving a hull.
//!
//! The roll and pitch of a falling jet, the smoke attached to a falling
//! helicopter and the death loops are not shown yet; ejected pilots
//! (`EjectPilotDie`) are not ported; trees do not stop a fall.
use crate::{Simulation, disabled::DisabledReason, locomotion::DEFAULT_GRAVITY};

/// An `FXList` and an `ObjectCreationList` played together.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Burst {
    pub fx: Option<String>,
    pub ocl: Option<String>,
}

/// `JetSlowDeathBehaviorModuleData` or `HelicopterSlowDeathBehaviorModuleData`,
/// on top of the slow death they extend.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CrashData {
    pub helicopter: bool,
    pub on_ground: Burst,
    pub initial: Burst,
    pub secondary: Burst,
    pub hit_ground: Burst,
    pub final_blow: Burst,
    pub blade: Burst,
    pub secondary_delay: u32,
    pub final_delay: u32,
    pub fall_how_fast: f32,
    pub orbit_turn: f32,
    pub orbit_speed: f32,
    pub orbit_damping: f32,
    pub min_spin: f32,
    pub max_spin: f32,
    pub spin_delay: f32,
    pub spin_amount: f32,
    pub blade_delay: [f32; 2],
    pub blade_bone: String,
    pub max_braking: f32,
    pub rubble: Option<String>,
}
impl CrashData {
    pub fn from_module(class: &str, b: &ih_ini::Block) -> Option<Self> {
        let helicopter = match class {
            "JetSlowDeathBehavior" => false,
            "HelicopterSlowDeathBehavior" => true,
            _ => return None,
        };
        let mut d = Self { helicopter, orbit_damping: 1.0, max_braking: 99999.0, ..Default::default() };
        let radians = std::f32::consts::PI / 180.0;
        for f in b.fields() {
            let v = f.values();
            let num = || {
                v.first()
                    .and_then(|s| ih_ini::values::scan_real(s.trim_end_matches('%').as_bytes()).ok())
                    .unwrap_or(0.0)
            };
            let name = || v.first().filter(|s| !s.eq_ignore_ascii_case("none")).cloned();
            // parseDurationReal
            let frames = || num() * (30.0 / 1000.0);
            match f.name.as_str() {
                "FXOnGroundDeath" => d.on_ground.fx = name(),
                "OCLOnGroundDeath" => d.on_ground.ocl = name(),
                "FXInitialDeath" => d.initial.fx = name(),
                "OCLInitialDeath" => d.initial.ocl = name(),
                "FXSecondary" => d.secondary.fx = name(),
                "OCLSecondary" => d.secondary.ocl = name(),
                "FXHitGround" => d.hit_ground.fx = name(),
                "OCLHitGround" => d.hit_ground.ocl = name(),
                "FXFinalBlowUp" => d.final_blow.fx = name(),
                "OCLFinalBlowUp" => d.final_blow.ocl = name(),
                "FXBlade" => d.blade.fx = name(),
                "OCLBlade" => d.blade.ocl = name(),
                "DelaySecondaryFromInitialDeath" => d.secondary_delay = crate::death::duration(num()),
                "DelayFinalBlowUpFromHitGround" => d.final_delay = crate::death::duration(num()),
                "DelayFromGroundToFinalDeath" => d.final_delay = frames() as u32,
                "FallHowFast" => d.fall_how_fast = num() / 100.0,
                "SpiralOrbitTurnRate" => d.orbit_turn = num() * radians / 30.0,
                "SpiralOrbitForwardSpeed" => d.orbit_speed = num() / 30.0,
                "SpiralOrbitForwardSpeedDamping" => d.orbit_damping = num(),
                "MinSelfSpin" => d.min_spin = num() * radians / 30.0,
                "MaxSelfSpin" => d.max_spin = num() * radians / 30.0,
                "SelfSpinUpdateDelay" => d.spin_delay = frames(),
                "SelfSpinUpdateAmount" => d.spin_amount = num() * radians,
                "MinBladeFlyOffDelay" => d.blade_delay[0] = frames(),
                "MaxBladeFlyOffDelay" => d.blade_delay[1] = frames(),
                "BladeBoneName" => d.blade_bone = name().unwrap_or_default(),
                "MaxBraking" => d.max_braking = num() / 900.0,
                "FinalRubbleObject" => d.rubble = name(),
                _ => {}
            }
        }
        Some(d)
    }
}

/// A falling aircraft.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Crash {
    /// `m_timerDeathFrame`: when it died, until the secondary explosion.
    pub died: u32,
    /// The frame it hit the ground.
    pub ground: u32,
    pub forward_angle: f32,
    pub forward_speed: f32,
    pub spin: f32,
    pub spin_up: bool,
    pub spin_frame: u32,
    /// Frames until the rotor flies off.
    pub blade: u32,
    /// `setMaxLift`, `setMaxTurnRate` and `setMaxBraking` on the locomotor.
    pub max_lift: f32,
    pub max_turn: f32,
    pub max_braking: f32,
}
impl Crash {
    pub(crate) fn hash(&self, h: &mut crate::state_hash::StateHash) {
        for v in [self.died, self.ground, self.spin_frame, self.blade, u32::from(self.spin_up)] {
            h.u32(v);
        }
        for v in [self.forward_angle, self.forward_speed, self.spin] {
            h.float(v);
        }
    }
}

impl Simulation {
    fn crash_burst(&mut self, id: u32, b: &Burst) {
        if let Some(fx) = &b.fx {
            let pos = self.objects[&id].position;
            self.play_fx(fx, pos, Some(id), None);
        }
        if let Some(ocl) = &b.ocl {
            self.create_ocl(ocl, id, None);
        }
    }

    /// `JetSlowDeathBehavior::onDie` on the ground. False when the slow death
    /// goes ahead.
    pub(crate) fn crash_on_ground(&mut self, id: u32, d: &CrashData) -> bool {
        if d.helicopter || self.significantly_above_terrain(id) {
            return false;
        }
        self.crash_burst(id, &d.on_ground);
        self.destroy_object(id);
        true
    }

    /// Both `beginSlowDeath`s, after the base class's.
    pub(crate) fn begin_crash(&mut self, id: u32, d: &CrashData) {
        let mut c = Crash {
            died: self.frame,
            max_lift: -DEFAULT_GRAVITY * (1.0 - d.fall_how_fast),
            max_turn: f32::MAX,
            max_braking: f32::MAX,
            ..Default::default()
        };
        if d.helicopter {
            // m_bladeFlyOffFrame is an UnsignedInt.
            c.blade = self.rng.real(d.blade_delay[0], d.blade_delay[1]) as u32;
            c.forward_angle = self.objects[&id].angle;
            c.forward_speed = d.orbit_speed;
            c.spin = d.min_spin;
            c.spin_up = true;
            c.max_braking = d.max_braking;
        } else {
            self.crash_burst(id, &d.initial);
            c.max_turn = 0.0;
        }
        if let Some(o) = self.objects.get_mut(&id) {
            o.crash = Some(c);
        }
    }

    /// Both `update`s, after the base class's.
    pub(crate) fn update_crash(&mut self, id: u32, d: &CrashData) {
        let Some(mut c) = self.objects.get(&id).and_then(|o| o.crash) else { return };
        let now = self.frame;
        if d.helicopter {
            if c.ground == 0 {
                self.spiral(id, d, &mut c);
            }
            let on_ground = self.height_above_terrain(id) <= 1.0;
            if c.ground == 0 && on_ground {
                c.ground = now;
                self.crash_burst(id, &d.hit_ground);
                let o = self.objects.get_mut(&id).unwrap();
                o.disabled.set(DisabledReason::Held, now, None);
                o.physics.vel = [0.0; 3];
            }
            self.objects.get_mut(&id).unwrap().crash = Some(c);
            if c.ground != 0 && now - c.ground > d.final_delay {
                self.crash_burst(id, &d.final_blow);
                let o = &self.objects[&id];
                let (at, angle, owner) = (o.position, o.angle, o.owner);
                if let Some(r) = d.rubble.as_ref().filter(|r| self.templates.objects.contains_key(*r)) {
                    let _ = self.create_object(r, at, angle, 0, owner);
                }
                self.destroy_object(id);
            }
            return;
        }
        if c.ground == 0 {
            if self.height_above_terrain(id) <= 0.0 {
                self.crash_burst(id, &d.hit_ground);
                c.ground = now;
            }
            if c.died != 0 && now - c.died >= d.secondary_delay {
                self.crash_burst(id, &d.secondary);
                c.died = 0;
            }
        } else if now - c.ground >= d.final_delay {
            self.crash_burst(id, &d.final_blow);
            self.destroy_object(id);
        }
        if let Some(o) = self.objects.get_mut(&id) {
            o.crash = Some(c);
        }
    }

    /// A helicopter's fall: spin on its axis, circle outward, lose the rotor.
    fn spiral(&mut self, id: u32, d: &CrashData, c: &mut Crash) {
        let now = self.frame;
        let o = self.objects.get_mut(&id).unwrap();
        o.angle = ih_math::angle_delta(0.0, o.angle + c.spin);
        if d.spin_delay != 0.0 && (now - c.spin_frame) as f32 > d.spin_delay {
            if c.spin_up {
                c.spin += d.spin_amount / 30.0;
                if c.spin > d.max_spin {
                    c.spin = d.max_spin;
                    c.spin_up = false;
                }
            } else {
                c.spin -= d.spin_amount / 30.0;
                if c.spin < d.min_spin {
                    c.spin = d.min_spin;
                    c.spin_up = true;
                }
            }
            c.spin_frame = now;
        }
        // applyMotiveForce
        let inv = 1.0 / o.physics.data.mass;
        o.physics.accel[0] += ih_math::cos(c.forward_angle) * c.forward_speed * inv;
        o.physics.accel[1] += ih_math::sin(c.forward_angle) * c.forward_speed * inv;
        o.physics.motive_expires = now + crate::locomotion::MOTIVE_FRAMES;
        o.physics.woken = true;
        c.forward_angle += d.orbit_turn;
        c.forward_speed *= d.orbit_damping;
        if c.blade > 0 {
            c.blade -= 1;
            if c.blade == 0 {
                let bone = (!d.blade_bone.is_empty()).then(|| self.logical_bone(id, &d.blade_bone)).flatten();
                let at = bone.unwrap_or(self.objects[&id].position);
                if let Some(fx) = &d.blade.fx {
                    self.play_fx(fx, at, None, None);
                }
                if let Some(ocl) = &d.blade.ocl {
                    self.create_ocl_at(ocl, id, at, None, None);
                }
            }
        }
    }
}
