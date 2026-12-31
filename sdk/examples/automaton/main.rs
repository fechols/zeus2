use std::rc::Rc;
use zeus::{Result, three::*};

async fn game() -> Result<()> {
    let renderer = Rc::new(WebGPURenderer::new());
    renderer.init().await?;
    let gltf = GLTFLoader.loadAsync("robot.glb").await?;
    gltf.scene.traverse(|node| {
        if node.isMesh() {
            node.castShadow.set(true);
        }
    });
    let scene = Scene::new()?;
    scene.setBackground(0x101a37);
    scene.add(&gltf.scene);
    let mixer = AnimationMixer::new(&gltf.scene);
    mixer.clipAction(&gltf.animations[0]).play();
    let geometry = CylinderGeometry::new(3.4, 3.6, 0.36, 72., 1.)?;
    let material = MeshStandardMaterial::new(Material {
        color: 0x596599,
        roughness: 0.7,
        ..Default::default()
    });
    let ground = Mesh::new(&geometry, &material)?;
    ground.position.set(0., -1.81, 0.);
    ground.receiveShadow.set(true);
    let key = DirectionalLight::new(0xfff0da, 3.8)?;
    key.position.set(4., 6., 4.);
    key.castShadow.set(true);
    key.setShadow(5., 1024, 0.);
    let fill = HemisphereLight::new(0xcfefff, 0xf7a5cc, 1.9)?;
    scene.add(&ground).add(&key).add(&fill);
    let (width, height) = zeus::picture_size();
    let camera = PerspectiveCamera::new(39., width as f32 / height as f32, 0.1, 100.)?;
    camera.position.set(3., 2., 7.7);
    camera.lookAt(0., 0.25, 0.);
    renderer.shadowMap.enabled.set(true);
    let mut last = None;
    renderer.clone().setAnimationLoop(move |ms| {
        mixer.update((ms - last.replace(ms).unwrap_or(ms)) * 0.001);
        renderer.render(&scene, &camera).unwrap();
    });
    zeus::log("Automaton for Rust running");
    Ok(())
}
fn play() {}
zeus::game!(game, play);
