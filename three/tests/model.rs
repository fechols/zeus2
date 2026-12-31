use zeus_three::{Model, Pose};

const ROBOT: &[u8] = include_bytes!("../../sdk/examples/automaton/game/robot.glb");
struct Embedded;
impl zeus_three::Source for Embedded {
    fn reserve(&mut self, _: usize) -> Result<(), String> {
        Ok(())
    }
    fn read(&mut self, _: &str) -> Result<Vec<u8>, String> {
        Err("unexpected external resource".into())
    }
}
fn load(bytes: &[u8]) -> Result<Model, String> {
    zeus_three::load(bytes, &mut Embedded)
}
#[test]
fn independent_animated_instances() {
    let model = load(ROBOT).unwrap();
    let mut pose = Pose::new(&model).unwrap();
    let idle = Pose::new(&model).unwrap();
    let claw = model.nodes.iter().position(|n| n.name == "Claw").unwrap() as u32;
    assert_eq!(model.clips[0].name, "Wave");
    assert_eq!(model.skins.len(), 1);
    assert!(model.nodes.iter().any(|n| n.skin == 0));
    pose.animate(3, 0, 0, 0.).unwrap();
    pose.animate(0, 0, 0, 1.).unwrap();
    let get = |pose: &Pose| pose.matrix(claw).elements[12];
    assert!((get(&idle) - 1.).abs() < 1e-5);
    assert!((get(&pose) - 1.643477).abs() < 1e-4, "claw x {}", get(&pose));
    pose.animate(1, 0, 0, 0.).unwrap();
    assert!((get(&pose) - get(&idle)).abs() < 1e-5);
}
#[test]
fn rejects_corrupt_assets() {
    for bytes in [&ROBOT[4..], &ROBOT[..ROBOT.len() - 1], &[ROBOT, b"?"].concat()] {
        assert!(load(bytes).is_err())
    }
    let mut m = load(ROBOT).unwrap();
    m.nodes[1].parent = 1;
    assert!(m.check().is_err());
    m.nodes[1].parent = 0;
    m.geometry[0].vertices[0].joints[0] = 4;
    assert!(m.check().is_err());
}
#[test]
fn primitive_limits() {
    for (kind, args) in [
        (1, [2., 1., 3., 0., 0.]),
        (2, [2., 4., 0., 0., 0.]),
        (3, [1., 16., 8., 0., 0.]),
        (4, [1., 2., 1., 24., 1.]),
        (5, [1., 2., 32., 1., 0.]),
        (6, [2., 0.25, 12., 48., 0.]),
    ] {
        let geometry = zeus_three::Geometry::primitive(kind, args).unwrap();
        let model = Model::single(geometry);
        model.check().unwrap();
    }
    assert!(zeus_three::Geometry::primitive(3, [f32::NAN; 5]).is_err());
    assert!(zeus_three::Geometry::primitive(7, [1.; 5]).is_err());
    assert!(load(b"glTF\x01\xff\xff\xff\xff\x0f").is_err());
}

#[test]
fn rejects_bad_skin_tracks_and_unsupported_version() {
    let mut m = load(ROBOT).unwrap();
    m.clips[0].tracks[0].times[1] = 0.;
    assert!(m.check().is_err());
    m.clips[0].tracks[0].times[1] = 0.5;
    m.geometry[0].vertices[0].weights = [0.; 4];
    assert!(m.check().is_err());
    let mut bytes = ROBOT.to_vec();
    bytes[4] += 1;
    assert!(load(&bytes).is_err());
}

#[test]
fn linear_step_and_cubic_animation_sampling() {
    use zeus_three::{Clip, Track};
    let mut m = load(ROBOT).unwrap();
    let node = m.nodes.iter().position(|n| n.name == "Core").unwrap() as u32;
    for (interpolation, values, x) in [
        (0, vec![0., 0., 0., 4., 0., 0.], 1.),
        (1, vec![0., 0., 0., 4., 0., 0.], 0.),
        // glTF packs the incoming tangent, value and outgoing tangent at each key.
        (
            2,
            vec![0., 0., 0., 0., 0., 0., 0., 0., 0., 0., 0., 0., 4., 0., 0., 0., 0., 0.],
            0.625,
        ),
    ] {
        m.clips = vec![Clip {
            name: "Translate".into(),
            tracks: vec![Track {
                node,
                channel: 0,
                interpolation,
                times: vec![0., 1.],
                values,
            }],
        }];
        m.check().unwrap();
        let mut pose = Pose::new(&m).unwrap();
        pose.animate(3, 0, 0, 0.).unwrap();
        pose.animate(0, 0, 0, 0.25).unwrap();
        assert!(
            (pose.matrix(node).elements[12] - x).abs() < 1e-6,
            "mode {interpolation}"
        );
    }
}

#[test]
fn checks_resources_before_allocating_or_traversing() {
    struct Budget {
        grants: usize,
        requested: Vec<usize>,
    }
    impl zeus_three::Source for Budget {
        fn reserve(&mut self, bytes: usize) -> zeus_three::Result<()> {
            self.requested.push(bytes);
            self.grants = self.grants.checked_sub(1).ok_or("quota")?;
            Ok(())
        }
        fn read(&mut self, _: &str) -> zeus_three::Result<Vec<u8>> {
            unreachable!()
        }
    }
    let mut all = Budget {
        grants: usize::MAX,
        requested: vec![],
    };
    zeus_three::load(ROBOT, &mut all).unwrap();
    assert!(all.requested.iter().sum::<usize>() > ROBOT.len());
    for grants in 0..all.requested.len() {
        let mut limited = Budget {
            grants,
            requested: vec![],
        };
        assert_eq!(zeus_three::load(ROBOT, &mut limited).err().unwrap(), "quota");
        assert_eq!(limited.requested, all.requested[..=grants]);
    }
    assert!(load(&[b'['; 129]).err().unwrap().contains("nesting"));
    let cyclic = br#"{"asset":{"version":"2.0"},"scenes":[{"nodes":[0]}],"nodes":[{"children":[0]}]}"#;
    assert!(load(cyclic).err().unwrap().contains("cyclic"));
    let oversized = br#"{"asset":{"version":"2.0"},"scenes":[{"nodes":[0]}],"nodes":[{"mesh":0}],"meshes":[{"primitives":[{"attributes":{"POSITION":0}}]}],"accessors":[{"type":"VEC3","componentType":5126,"count":1000001}]}"#;
    assert!(load(oversized).err().unwrap().contains("1000000 vertices"));
}
