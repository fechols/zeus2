use std::rc::Rc;
use zeus::{Result, three::*};

async fn test() -> Result<()> {
    let parent = Group::new()?;
    let child = Object3D::new()?;
    parent.position.set(1., 2., -3.);
    parent.rotation.set(0.4, -0.7, 0.2);
    parent.scale.set(2., 0.5, 3.);
    child.position.set(-0.5, 1., 2.);
    assert_eq!(parent.add(&child).id(), parent.id());
    let [x, y, z] = child.getWorldPosition(&Vector3::default())?.toArray();
    zeus::log(&format!("sample {x} {y} {z} 0"));
    parent.scale.setScalar(1.);
    child.lookAt(2., 4., -5.);
    let [x, y, z, w] = child.quaternion.get().0;
    zeus::log(&format!("sample {x} {y} {z} {w}"));
    let angles = || {
        let [x, y, z] = child.rotation.toArray();
        zeus::log(&format!("sample {x} {y} {z} {}", child.quaternion.w.get()));
    };
    let quat = || {
        let [x, y, z, w] = child.quaternion.get().0;
        zeus::log(&format!("sample {x} {y} {z} {w}"));
    };
    angles();
    child.rotation.set(0., 0., 0.);
    quat();
    child.quaternion.setFromAxisAngle(&Vector3::new(1., 0., 0.), 0.6);
    child.quaternion.z.set(0.1);
    angles();
    child.updateMatrixWorld()?;
    let e = child.matrixWorld.get().elements;
    zeus::log(&format!("sample {} {} {} {}", e[0], e[1], e[2], e[3]));
    child.rotation.y.set(-0.37);
    quat();
    child.rotation.set(0.1, 0.2, 0.3);
    child.quaternion.set(Quaternion::default());
    angles();
    child.updateMatrixWorld()?;
    let e = child.matrixWorld.get().elements;
    zeus::log(&format!("sample {} {} {} {}", e[8], e[9], e[10], e[11]));
    let copy = parent.clone(true)?;
    parent.remove(&child);
    assert!(child.parent().is_none() && copy.children().len() == 1);
    let renderer = WebGPURenderer::new();
    renderer.init().await?;
    let model = GLTFLoader.loadAsync("robot.glb").await?;
    let bounds = Box3::default();
    let size = Vector3::default();
    bounds.setFromObject(&model.scene)?.getSize(&size);
    assert!((size.toArray()[1] - 3.95).abs() < 1e-4);
    let mixer = AnimationMixer::new(&model.scene);
    let mesh = model.scene.getObjectByName("Robot").unwrap();
    assert!(mesh.isSkinnedMesh() && mesh.material().is_some());
    let claw = mesh.skeleton.getBoneByName("Claw").unwrap();
    assert_eq!(claw.id(), model.scene.getObjectByName("Claw").unwrap().id());
    let sample = || {
        model.scene.updateMatrixWorld().unwrap();
        let e = claw.matrixWorld.get().elements;
        zeus::log(&format!("sample {} {} {} {}", e[0], e[1], e[12], e[13]));
    };
    let wave = mixer.clipAction(&model.animations[0]);
    assert!(Rc::ptr_eq(&wave, &mixer.clipAction(&model.animations[0])));
    wave.play();
    mixer.update(0.25);
    sample();
    wave.setPaused(true);
    mixer.update(0.5);
    sample();
    wave.setPaused(false);
    assert!(std::ptr::eq(mixer.setTime(1.), &mixer));
    sample();
    mixer.clipAction(&model.animations[1]).play().crossFadeFrom(&wave, 0.5);
    mixer.update(0.25);
    sample();
    mixer.stopAllAction();
    sample();
    claw.rotation.z.set(0.35);
    claw.position.add(&Vector3::new(0.25, 0., 0.));
    sample();
    mesh.material().unwrap().borrow_mut().roughness = 0.375;
    model.scene.updateMatrixWorld()?;
    let mut material = std::mem::MaybeUninit::uninit();
    unsafe {
        assert!(zeus::sys::zeusThreeGet(mesh.id(), material.as_mut_ptr()));
        assert_eq!(material.assume_init().params[2], 0.375);
    }
    let _png = TextureLoader(&renderer).loadAsync("stripes.png").await?;

    let texture = TextureLoader(&renderer).loadAsync("tile.ktx2").await?;
    let target = renderer.createRenderTarget(128, 128)?;
    let scene = Scene::new()?;
    scene.setEnvironment(Some(texture.clone()));
    let sun = DirectionalLight::new(0xffffff, 0.5)?;
    sun.position.set(2., 0., 3.);
    let rig = Group::new()?;
    rig.position.set(1., 0., 0.);
    sun.target.position.set(1., 0., 0.);
    rig.add(&sun.target);
    scene.add(&rig).add(&sun);
    let camera = OrthographicCamera::new(-2., 2., 2., -2., 0.1, 10.)?;
    camera.position.set(0., 0., 4.);
    let mut geo = BufferGeometry::new();
    geo.setAttribute(
        "position",
        BufferAttribute {
            array: vec![-1., -1., 0., 1., -1., 0., 0., 1., 0.],
            itemSize: 3,
        },
    )
    .setIndex(vec![0, 1, 2]);
    scene.add(&Mesh::new(
        &geo,
        &MeshStandardMaterial::new(Material {
            map: Some(texture),
            ..Default::default()
        }),
    )?);
    renderer.setRenderTarget(Some(target.clone()));
    renderer.render(&scene, &camera)?;
    renderer.setRenderTarget(None);
    let geometry = BoxGeometry::new(1., 1., 1.)?;
    scene.add(&Mesh::new(
        &geometry,
        &MeshBasicMaterial::new(Material {
            map: Some(target.texture.clone()),
            ..Default::default()
        }),
    )?);
    renderer.render(&scene, &camera)?;
    Ok(())
}
fn play() {}
zeus::game!(test, play);
