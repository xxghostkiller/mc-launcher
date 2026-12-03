//! Hardware oracle for the user's private representative shader. The test data is synthetic.
use super::{exact_meshlet_fold, host::{Dispatch, Host, Root, Stride, View}, set_host_max_wave, validator::Validator};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_R32_TYPELESS;

#[test]
#[ignore = "requires the private shader named in VICTORY_MESHLET_TEST_FILE and a wave32 D3D12 adapter"]
fn representative_meshlet_writes_indirect_arguments_and_preserves_other_records() {
    let bytes = std::fs::read(std::env::var_os("VICTORY_MESHLET_TEST_FILE").expect("test fixture")).unwrap();
    assert_eq!(blake3::hash(&bytes).to_hex().as_str(), "6b82bc7d22016cb5d2ce3fdcd63ea5f0861c63e7c598e7862497323ec480d6a1");
    set_host_max_wave(32);
    let mut shader = exact_meshlet_fold(&bytes).expect("exact fold");
    Validator::load(Validator::default_path().as_deref()).unwrap().validate(&mut shader.dxil).unwrap();
    let host = Host::new(false).expect("D3D12 hardware");
    let (root,pso) = host.compute_pipeline(&shader).expect("compute PSO on hardware");
    for target in [0, 2] {
        let zeros = [0u32; 128];
        let mut jobs = zeros;
        // Zero input meshlets, indirect record number, and status-record stride.
        jobs[11] = target as u32;
        let mut params = zeros;
        params[1] = 4;
        let seed: Vec<u32> = (0..64).map(|i| 0x53470000 | i).collect();
        let src = |data| View::Buffer { data, stride: Stride::Raw };
        let mut views: Vec<_> = (0..57).map(|_| src(&zeros)).collect();
        views[49] = src(&jobs);
        views[50] = src(&params);
        for view in &mut views[51..56] {
            *view = View::TypedUav { data: &seed, format: DXGI_FORMAT_R32_TYPELESS, elem_bytes: 4 };
        }
        views[56] = View::Cbv(&zeros);
        let mut ud = vec![0; shader.user_data_dwords() as usize];
        ud[5] = 48 * 32;
        let strides = vec![0; 128];
        let out = host.dispatch(&root, &pso, &Dispatch {
            roots: vec![(0, Root::Constants(ud)), (1, Root::View { srv: true, data: strides })],
            views: &views, samplers: &[], groups: [1, 1, 1],
        }).expect("completed dispatch and fenced readback");
        let mut expected = vec![seed.clone();5];
        // Console epilogue: u14[target] receives a five-DWORD indexed indirect record.
        // With no collected triangles its count is zero, instance count one, and -1 >> 1
        // is its first index. u15 preserves the three input flag bits and sets 'ready'.
        expected[4][target*5..target*5+5].copy_from_slice(&[0,1,0x7fff_ffff,0,0]);
        expected[2][target] = (seed[target] & 0x7000_0000) | 0x8000_0000;
        for (slot,(got,want)) in out.iter().zip(&expected).enumerate() {
            assert_eq!(got,want,"output UAV {slot}, target record {target}");
        }
        assert_eq!(out.len(),expected.len());
    }
    eprintln!("D3D12 hardware completed both record selections; five UAVs checked for each dispatch");
}
