use super::*;

#[test]
fn scene_ownership_and_shared_mesh_budget() {
    let ram = Ram::new();
    let Some((mut e, _, _)) = engine(&ram) else { return };
    let before = e.vram_held();
    let mut three = |args: &[u64]| e.call(&ram, spec::THREE, args);
    let a = three(&[1, 1]);
    let b = three(&[1, 2]);
    let one = 1f32.to_bits() as u64;
    let mesh = three(&[2, 1, one, one, one, 0, 0]);
    let copy = three(&[4, mesh]);
    assert!(a != 0 && b != 0 && mesh != 0 && copy != 0);
    assert_eq!(three(&[7, a, b]), 1);
    assert_eq!(three(&[7, b, mesh]), 1);
    assert_eq!(three(&[7, mesh, a]), 0); // cycle, tree must be unchanged
    assert_eq!(three(&[11, a, 0]), b);
    assert_eq!(three(&[7, a, mesh]), 1);
    assert_eq!(three(&[11, b, 0]), 0);
    assert_eq!(three(&[11, mesh, u32::MAX as u64]), a);
    for id in [mesh, b, a] {
        assert_eq!(three(&[6, id]), 1);
    }
    assert_eq!(three(&[5, mesh]), 0); // stale
    assert!(e.vram_held() > before);
    assert_eq!(e.call(&ram, spec::THREE, &[6, copy]), 1);
    assert_eq!(e.vram_held(), before);
}

#[test]
fn property_batch_is_atomic_and_checks_guest_ranges() {
    let ram = Ram::new();
    let Some((mut e, _, _)) = engine(&ram) else { return };
    let mut three = |args: &[u64]| e.call(&ram, spec::THREE, args);
    let a = three(&[1, 2]);
    let p = ram.bytes(&[0; 272]);
    assert_eq!(three(&[10, a, p]), 1);
    let before = ram.read(p, 136).unwrap();
    assert!(ram.write(p + 8, &[0; 4])); // black, followed by an invalid ID
    assert_eq!(three(&[9, p, 2]), 0);
    assert_eq!(three(&[10, a, p]), 1);
    assert_eq!(before, ram.read(p, 136).unwrap());
    assert!(ram.write(p + 40, &f32::NAN.to_ne_bytes()));
    assert_eq!(three(&[9, p, 1]), 0);
    assert_eq!(three(&[9, END - 1, 1]), 0);
    assert_eq!(three(&[3, p, 3, END, 3, 0, 0, 0]), 0);
    assert_eq!(three(&[9, p, u32::MAX as u64]), 0);
    assert_eq!(three(&[6, a]), 1);
}

#[test]
fn instance_memory_uses_aggregate_pages_and_refunds_failures() {
    struct Budget(Arc<Mutex<u64>>);
    impl SharedBudget for Budget {
        fn take(&self, pages: u64) -> bool {
            let mut remaining = self.0.lock().unwrap();
            if *remaining < pages {
                return false;
            }
            *remaining -= pages;
            true
        }
        fn give(&self, pages: u64) {
            *self.0.lock().unwrap() += pages
        }
    }
    let ram = Ram::new();
    let Some((mut e, _, _)) = engine(&ram) else { return };
    let remaining = Arc::new(Mutex::new(1));
    e.three.share_budget(Arc::new(Budget(remaining.clone())));
    let groups = (0..16).map(|_| e.call(&ram, spec::THREE, &[1, 2])).collect::<Vec<_>>();
    assert!(groups.iter().all(|&id| id != 0));
    assert_eq!(e.call(&ram, spec::THREE, &[1, 2]), 0);
    assert_eq!(*remaining.lock().unwrap(), 0);
    let mut scratch = e.three_decode_budget();
    assert!(!scratch(65536));
    for id in groups {
        assert_eq!(e.call(&ram, spec::THREE, &[6, id]), 1);
    }
    assert_eq!(*remaining.lock().unwrap(), 1);
    assert!(scratch(8192));
    assert!(scratch(57344));
    assert!(!scratch(1));
    assert_eq!(*remaining.lock().unwrap(), 0);
    drop(scratch);
    assert_eq!(*remaining.lock().unwrap(), 1);
}

#[test]
fn glb_upload_charges_geometry_once_and_refunds_the_last_reference() {
    struct Embedded;
    impl zeus_three::Source for Embedded {
        fn reserve(&mut self, _: usize) -> zeus_three::Result<()> {
            Ok(())
        }
        fn read(&mut self, _: &str) -> zeus_three::Result<Vec<u8>> {
            unreachable!()
        }
    }
    let ram = Ram::new();
    let Some((mut e, _, _)) = engine(&ram) else { return };
    let load = || {
        zeus_three::load(
            include_bytes!("../../../sdk/examples/automaton/game/robot.glb"),
            &mut Embedded,
        )
        .unwrap()
    };
    let model = load();
    let bytes = model.gpu_bytes();
    assert_eq!(bytes, 1080 * (80 + 4));
    let base = e.vram_held();
    e.set_vram_budget(base + bytes - 1);
    assert!(e.three_model(model).is_err());
    assert_eq!(e.vram_held(), base);
    e.set_vram_budget(u64::MAX);
    let first = e.three_model(load()).unwrap();
    let second = e.call(&ram, spec::THREE, &[4, first]);
    assert_ne!(second, 0);
    assert_eq!(e.vram_held(), base + bytes);
    assert_eq!(e.call(&ram, spec::THREE, &[6, first]), 1);
    assert_eq!(e.vram_held(), base + bytes);
    assert_eq!(e.call(&ram, spec::THREE, &[6, second]), 1);
    assert_eq!(e.vram_held(), base);
}
