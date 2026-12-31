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
fn wide_properties_round_trip_and_reject_truncated_handles() {
    struct Wide(Ram);
    impl Memory for Wide {
        fn wide(&self) -> bool {
            true
        }
        fn read(&self, addr: u64, len: usize) -> Option<Vec<u8>> {
            self.0.read(addr, len)
        }
        fn write(&self, addr: u64, bytes: &[u8]) -> bool {
            self.0.write(addr, bytes)
        }
    }
    let ram = Wide(Ram::new());
    let Some((mut e, _, _)) = engine(&ram.0) else { return };
    let mut three = |args: &[u64]| e.call(&ram, spec::THREE, args);
    let id = three(&[1, 2]);
    let p = ram.0.bytes(&[0; 320]);
    assert_eq!(three(&[10, id, p]), 1);
    assert!(ram.write(p + 64, &1.25f32.to_le_bytes()));
    assert_eq!(three(&[9, p, 1]), 1);
    let ids = ram.0.bytes(&[id as u32, id as u32].map(u32::to_le_bytes).concat());
    assert_eq!(three(&[23, ids, 2, p]), 1);
    assert_eq!(ram.read(p + 160 + 64, 4).unwrap(), 1.25f32.to_le_bytes());
    assert!(ram.write(p + 60, &1u32.to_le_bytes()));
    assert_eq!(three(&[9, p, 1]), 0);
    assert_eq!(three(&[6, id]), 1);
}

#[test]
fn replacing_geometry_keeps_it_alive_until_the_last_mesh_is_released() {
    let ram = Ram::new();
    let Some((mut e, _, _)) = engine(&ram) else { return };
    let before = e.vram_held();
    let one = 1f32.to_bits() as u64;
    let mut three = |args: &[u64]| e.call(&ram, spec::THREE, args);
    let mesh = three(&[2, 1, one, one, one, 0, 0]);
    let source = three(&[2, 2, one, one, 0, 0, 0]);
    assert_eq!(three(&[24, mesh, source]), 1);
    let copy = three(&[4, mesh]);
    assert_eq!(three(&[6, source]), 1);
    assert_eq!(three(&[24, mesh, source]), 0);
    assert_eq!(three(&[6, mesh]), 1);
    assert!(e.vram_held() > before);
    assert_eq!(e.call(&ram, spec::THREE, &[6, copy]), 1);
    assert_eq!(e.vram_held(), before);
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

#[test]
fn wide_three_records_and_addresses_round_trip_without_truncation() {
    // Map only a sparse window above 4 GiB. Any narrowed address fails.
    struct Wide(Ram);
    const HIGH: u64 = 1 << 32;
    impl Memory for Wide {
        fn wide(&self) -> bool { true }
        fn read(&self, addr: u64, len: usize) -> Option<Vec<u8>> {
            self.0.read(addr.checked_sub(HIGH)?, len)
        }
        fn write(&self, addr: u64, bytes: &[u8]) -> bool {
            addr.checked_sub(HIGH).is_some_and(|a| self.0.write(a, bytes))
        }
    }
    let mem = Wide(Ram::new());
    let Some((mut e, _, _)) = engine(&mem.0) else { return };
    let mut three = |args: &[u64]| e.call(&mem, spec::THREE, args);
    let (a, b) = (three(&[1, 2]), three(&[1, 2]));
    let p = HIGH + BASE;
    assert_eq!(three(&[10, a, p]), 1);
    assert_eq!(three(&[10, b, p + 160]), 1);
    for i in 0..6u64 {
        assert!(mem.write(p + 16 + i * 8, &(i + 1).to_le_bytes()));
    }
    assert!(mem.write(p + 64, &7f32.to_le_bytes()));
    assert!(mem.write(p + 160 + 68, &9f32.to_le_bytes()));
    assert!(mem.write(p + 316, &12f32.to_le_bytes()));
    let original = mem.read(p, 320).unwrap();
    assert_eq!(three(&[9, p, 2]), 1);
    assert_eq!(three(&[10, a, p + 320]), 1);
    assert_eq!(three(&[10, b, p + 480]), 1);
    assert_eq!(mem.read(p + 320, 320).unwrap(), original);

    assert!(mem.write(p + 640, bytemuck::cast_slice(&[a as u32, b as u32])));
    assert_eq!(three(&[20, p + 640, 2, p + 648]), 1);
    assert_eq!(mem.read(p + 648 + 48, 4).unwrap(), 7f32.to_le_bytes());
    assert_eq!(mem.read(p + 648 + 64 + 52, 4).unwrap(), 9f32.to_le_bytes());

    // A malformed second handle must reject the whole update, including a's edit.
    assert!(mem.write(p + 64, &22f32.to_le_bytes()));
    assert!(mem.write(p + 160 + 56, &HIGH.to_le_bytes()));
    assert_eq!(three(&[9, p, 2]), 0);
    assert_eq!(three(&[10, a, p + 320]), 1);
    assert_eq!(mem.read(p + 320, 160).unwrap(), original[..160]);
    assert_eq!(three(&[10, a + HIGH, p]), 0);
    assert_eq!(three(&[10, a, HIGH + END - 159]), 0);
    assert_eq!(three(&[9, HIGH + END - 319, 2]), 0);
    assert_eq!(three(&[9, p, HIGH + 1]), 0);
    assert_eq!(three(&[9, u64::MAX, 1]), 0);
    for id in [a, b] {
        assert_eq!(three(&[6, id]), 1);
    }
}
