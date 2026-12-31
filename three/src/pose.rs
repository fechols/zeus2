//! One independently animated instance. Track bindings use node IDs, so
//! repeated names and two instances of the same file are unambiguous.
use super::*;
use std::sync::Arc;
use threers::{
    Scene,
    animation::three::*,
    core::{Object3D, ObjectId},
    math::Matrix4,
};

pub struct Pose {
    scene: Scene,
    ids: Vec<ObjectId>,
    mixer: AnimationMixer<SceneKind>,
    actions: Vec<ActionId>,
}
impl Pose {
    pub fn new(model: &Model) -> Result<Self> {
        let mut scene = Scene::new();
        let mut ids = Vec::new();
        for n in &model.nodes {
            let mut o = Object3D::group();
            o.name = n.name.clone();
            (o.position, o.quaternion, o.scale) = Matrix4 { elements: n.transform }.decompose();
            let parent = if n.parent == NONE {
                scene.root
            } else {
                ids[n.parent as usize]
            };
            ids.push(scene.add_to(parent, o));
        }
        let mut mixer = AnimationMixer::new(MixerRoot::Node(scene.root));
        let mut actions = Vec::new();
        let mut host = SceneHost::new(&mut scene.arena);
        for c in &model.clips {
            let mut tracks = Vec::new();
            for t in &c.tracks {
                let name = format!(
                    "{}.{}",
                    SceneHost::uuid_of(ids[t.node as usize]),
                    ["position", "quaternion", "scale"][t.channel as usize]
                );
                let ty = if t.channel == 1 {
                    ValueType::Quaternion
                } else {
                    ValueType::Vector
                };
                let mut track =
                    KeyframeTrack::new(ty, name, t.times.clone(), TrackValues::Numeric(t.values.clone()), None)
                        .map_err(|_| "invalid keyframes")?;
                track.set_interpolation(
                    [
                        Interpolation::Linear,
                        Interpolation::Discrete,
                        Interpolation::GltfCubicSpline,
                    ][t.interpolation as usize],
                );
                tracks.push(track);
            }
            let clip = AnimationClip::new(&c.name, -1., tracks);
            actions.push(
                mixer
                    .clip_action(&mut host, Arc::new(clip), None, None)
                    .map_err(|_| "invalid property binding")?
                    .ok_or("missing animation")?,
            );
        }
        scene.update_world();
        Ok(Self {
            scene,
            ids,
            mixer,
            actions,
        })
    }
    pub fn matrix(&self, i: u32) -> Matrix4 {
        self.scene.get(self.ids[i as usize]).unwrap().matrix_world
    }
    /// Exchange local transforms with the live cartridge hierarchy. The mixer
    /// only owns bound channels, so edits to other channels survive sampling.
    pub fn set_local(&mut self, index: usize, src: &Object3D) {
        let dst = self.scene.get_mut(self.ids[index]).unwrap();
        dst.position = src.position;
        dst.quaternion = src.quaternion;
        dst.scale = src.scale;
    }
    pub fn local(&self, index: usize) -> &Object3D {
        self.scene.get(self.ids[index]).unwrap()
    }
    /// Commands in zeus_three.h, in seconds. The game alone advances time.
    pub fn animate(&mut self, op: u32, clip: u32, other: u32, value: f64) -> Result<()> {
        check(value.is_finite() && value.abs() <= 1e7, "invalid animation time")?;
        let mixer = &mut self.mixer;
        let mut host = SceneHost::new(&mut self.scene.arena);
        let action = |i: u32| self.actions.get(i as usize).copied().ok_or("invalid clip");
        match op {
            0 => {
                mixer.update(&mut host, value);
            }
            1 => {
                mixer.set_time(&mut host, value);
            }
            2 => mixer.stop_all_action(&mut host),
            3 => {
                mixer.play(&mut host, action(clip)?);
            }
            4 => mixer.stop(&mut host, action(clip)?),
            5 => mixer.action_mut(action(clip)?).unwrap().paused = value != 0.,
            6 => mixer.set_effective_time_scale(action(clip)?, value),
            7 => mixer.set_effective_weight(action(clip)?, value),
            8 => {
                check((LOOP_ONCE..=LOOP_PING_PONG).contains(&other), "invalid loop mode")?;
                mixer
                    .action_mut(action(clip)?)
                    .unwrap()
                    .set_loop(other, if value < 0. { f64::INFINITY } else { value });
            }
            9 => {
                check(value > 0., "invalid fade duration")?;
                mixer.cross_fade_from(action(clip)?, action(other)?, value, false);
            }
            10 => mixer.reset(action(clip)?),
            _ => return Err("unknown animation command".into()),
        }
        self.scene.update_world();
        Ok(())
    }
}
