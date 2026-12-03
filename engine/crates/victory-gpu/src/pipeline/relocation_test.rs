//! Opt-in smoke against a user-private archived translation. Exercises the
//! production command recorder and its HostList scratch allocation on D3D12.
use super::*;
use crate::{host::{self, Host}, relocation};
use std::{path::PathBuf, fs};

fn put(buf: &mut [u8], offset: usize, value: u32) {
    buf[offset..offset+4].copy_from_slice(&value.to_le_bytes());
}

fn exercise(host: &Host, guest: &HostPipeline, inputs: &[Vec<u8>], expected_bucket: Option<usize>) -> Vec<u8> {
    let dev = &host.device;
    let list = host.new_list().unwrap();
    let before = crate::host::pass_samples::relocation_test_counts();
    // A nonzero table base checks that restoring root dword five after the
    // classifier points the original program back to the same four views.
    let base = 2u32;
    unsafe {
        let make_heap = |ty, count| -> ID3D12DescriptorHeap {
            dev.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                Type:ty, NumDescriptors:count, Flags:D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE, ..Default::default()
            }).unwrap()
        };
        let live_views = crate::descriptor::host::HostHeap::new(false,8).unwrap();
        let views = live_views.heap.clone();
        let sampler = make_heap(D3D12_DESCRIPTOR_HEAP_TYPE_SAMPLER,1);
        let stride = dev.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV);
        let gpu = |i| D3D12_GPU_DESCRIPTOR_HANDLE { ptr:views.GetGPUDescriptorHandleForHeapStart().ptr + u64::from(i * stride) };
        let mut uploads = Vec::new();
        let mut data = Vec::new();
        let mut records=[[0u32;8];4];
        let mut guests=Vec::new();
        let mut actual_move=None;
        for (i,bytes) in inputs.iter().enumerate() {
            let n = bytes.len() as u64;
            let (upload, ptr) = host.upload_buffer(n).unwrap();
            std::ptr::copy_nonoverlapping(bytes.as_ptr(),ptr,bytes.len());
            if i == 3 {
                let address = bytes.as_ptr() as u64;
                crate::descriptor::create_cbv(std::ptr::null(),&[address as u32,(address>>32) as u32,256,0],records[i].as_mut_ptr() as u64);
                let (scratch,gpu,to)=list.scratch_held(256).unwrap();
                std::ptr::copy_nonoverlapping(bytes.as_ptr(),to,bytes.len());
                live_views.constant_at(base+3,&scratch,gpu,256);
            } else {
                let object=crate::resource::test_buffer(n);
                // test_buffer transfers one guest COM reference; release it
                // after the native queue has finished reading its views.
                guests.push(<windows::core::IUnknown as windows::core::Interface>::from_raw(object.cast_mut().cast()));
                let gw=if i==2 {[0,1,0,0,128,8,0,0,0,0]} else {[39,1,0,0,(n/4) as u32,0,0,0,1,0]};
                let handle=records[i].as_mut_ptr() as u64;
                crate::descriptor::create_uav(std::ptr::null(),object,std::ptr::null(),&gw,handle);
                let buffer = if i==2 {
                    let mut batch=crate::descriptor::host::TableBatch::default();
                    let (_,w)=live_views.make_move_into(base+2,handle,1,&mut batch).unwrap();
                    live_views.flush_table_batch(&mut batch);
                    let witness=w.expect("actual host publisher emitted a proven raw view");
                    let held=live_views.kept_in(base+2).unwrap();
                    assert_eq!(witness.resource,windows::core::Interface::as_raw(&held) as usize);
                    actual_move=Some(witness);
                    held
                } else { host.uav_buffer(n).unwrap() };
                list.list.ResourceBarrier(&[host::transition(&buffer,D3D12_RESOURCE_STATE_COMMON,D3D12_RESOURCE_STATE_COPY_DEST)]);
                let start=if i==2 {actual_move.unwrap().offset} else {0};
                list.list.CopyBufferRegion(&buffer,start,&upload,0,n);
                list.list.ResourceBarrier(&[host::transition(&buffer,D3D12_RESOURCE_STATE_COPY_DEST,D3D12_RESOURCE_STATE_UNORDERED_ACCESS)]);
                if i!=2 { live_views.raw_uav_at(base+i as u32,&buffer,0,n); }
                data.push(buffer);
            }
            uploads.push(upload);
        }
        let table=records.as_ptr() as u64;
        assert!(relocation::valid_views(table,None).is_err());
        let witness=actual_move.unwrap();
        assert!(witness.retained(1,&live_views,base+2));
        assert!(!witness.retained(2,&live_views,base+2));
        assert!(!witness.retained(1,&live_views,base+1));
        assert!(relocation::valid_views(table,Some(&witness)).unwrap());
        relocation::committed_table(&live_views,base).expect("all four distinct committed resources");
        live_views.raw_uav_at(base+1,&data[0],0,32);
        assert!(matches!(relocation::committed_table(&live_views,base),Err(relocation::audit::Event::HostAlias)));
        live_views.raw_uav_at(base+1,&data[1],0,32);
        let mut stale=witness;stale.record[2]=stale.record[2].wrapping_add(1);
        assert!(relocation::valid_views(table,Some(&stale)).is_err());
        let saved_arg=records[1];
        records[1]=records[0]; // guest heap/args overlap despite distinct GPU buffers
        assert!(matches!(relocation::valid_views(table,Some(&witness)),Err(relocation::audit::Event::GuestAlias)));
        records[1]=saved_arg;
        std::hint::black_box(&records);
        let mut words = [0u32;8]; words[5] = base*32;
        let arg = D3D12_INDIRECT_ARGUMENT_DESC {Type:D3D12_INDIRECT_ARGUMENT_TYPE_DISPATCH,..Default::default()};
        let mut sig: Option<ID3D12CommandSignature> = None;
        dev.CreateCommandSignature(&D3D12_COMMAND_SIGNATURE_DESC {
            ByteStride:12, NumArgumentDescs:1,pArgumentDescs:&arg,NodeMask:0
        },None,&mut sig).unwrap();
        list.list.SetDescriptorHeaps(&[Some(views.clone()),Some(sampler)]);
        list.list.SetComputeRootSignature(&guest.root);
        list.list.SetPipelineState(&guest.pso);
        list.list.SetComputeRoot32BitConstants(0,8,words.as_ptr().cast(),0);
        if expected_bucket.is_some() {
            if std::env::var_os("VICTORY_TEST_CONDITIONAL_TIMER").is_some() {
                crate::host::pass_samples::select_one_conditional_test();
            }
            relocation::record(&list,guest,(0,&words),[gpu(base),gpu(base+3)],sig.as_ref().unwrap()).unwrap();
        } else {
            list.list.Dispatch(1,1,1);
        }
        let len: usize = inputs[..3].iter().map(Vec::len).sum();
        let read = host.read_back_buffer(len as u64).unwrap();
        let mut offset = 0u64;
        for (i,buffer) in data.iter().enumerate() {
            let n = inputs[i].len() as u64;
            list.list.ResourceBarrier(&[host::transition(buffer,D3D12_RESOURCE_STATE_UNORDERED_ACCESS,D3D12_RESOURCE_STATE_COPY_SOURCE)]);
            let start=if i==2 {witness.offset} else {0};
            list.list.CopyBufferRegion(&read,offset,buffer,start,n);
            offset += n;
        }
        list.close();
        host.execute_sync_internal(&list);
        let fence: ID3D12Fence = dev.CreateFence(0,D3D12_FENCE_FLAG_NONE).unwrap();
        host.queue().Signal(&fence,1).unwrap();
        fence.SetEventOnCompletion(1,Default::default()).unwrap();
        if let Some(bucket) = expected_bucket
            && std::env::var_os("VICTORY_TEST_CONDITIONAL_TIMER").is_some() {
            let elapsed = crate::host::pass_samples::check_conditional_test(&list, windows::core::Interface::as_raw(&guest.pso) as usize);
            let mut expected=before;
            expected[bucket]+=1;
            assert_eq!(crate::host::pass_samples::relocation_test_counts(),expected,
                "sampled private dispatch dimensions and classifier reason did not match");
            println!("verified private decision bucket {bucket}, one conditional ExecuteIndirect timestamp, us={elapsed:.3}");
        }
        let mut ptr=std::ptr::null_mut();
        read.Map(0,None,Some(&mut ptr)).unwrap();
        let bytes=std::slice::from_raw_parts(ptr.cast::<u8>(),len).to_vec();
        read.Unmap(0,Some(&D3D12_RANGE {Begin:0,End:0}));
        bytes
    }
}

#[test]
#[ignore = "requires explicit private relocation fixture and original DXIL paths on a D3D12 machine"]
fn private_relocation_record_hit_and_miss() {
    let fixture = PathBuf::from(std::env::var_os("VICTORY_TEST_RELOCATION_INPUTS").unwrap());
    let code = fs::read(std::env::var_os("VICTORY_TEST_RELOCATION_STOCK").unwrap()).unwrap();
    let host = host::host().unwrap();
    let param = D3D12_ROOT_PARAMETER1 {
        ParameterType:D3D12_ROOT_PARAMETER_TYPE_32BIT_CONSTANTS,ShaderVisibility:D3D12_SHADER_VISIBILITY_ALL,
        Anonymous:D3D12_ROOT_PARAMETER1_0 {Constants:D3D12_ROOT_CONSTANTS {ShaderRegister:0,RegisterSpace:0,Num32BitValues:8}},
    };
    let (root,_) = root_signature(&host.device,&[param],&[],true).unwrap();
    let pso = unsafe {host.device.CreateComputePipelineState(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
        pRootSignature:std::mem::transmute_copy(&root),CS:D3D12_SHADER_BYTECODE {
            pShaderBytecode:code.as_ptr().cast(),BytecodeLength:code.len()
        },..Default::default()
    })}.unwrap();
    let guest = HostPipeline {
        compute:true, mesh:false, pso, root, stages:vec![], slots:0, inputs:vec![], rects:false,
        name:"relocation smoke".into(),state:String::new()
    };
    let mut image: Vec<Vec<u8>> = (0..4).map(|i| fs::read(fixture.join(format!("slot{i}.bin"))).unwrap()).collect();
    assert_eq!(image.iter().map(Vec::len).collect::<Vec<_>>(),[1434624,32,1024,256]);
    image[1].fill(0xbd);
    let original=image.clone();
    let mode = relocation::partial_mode();
    for case in ["free","empty","no-move","move","fragmented"] {
        image.clone_from(&original);
        image[2].fill(0xec);
        let fragmented=case=="fragmented";
        if case=="empty" { put(&mut image[3],24,u32::MAX); put(&mut image[3],28,u32::MAX); }
        if fragmented {
            image[0].fill(0xcc); image[2].fill(0xec);
            let mut head=32;
            let mut tail=0;
            for i in 0..9 {
                let units = (4+i%3) as u32;
                let tag = units | if i%4>=2 { 1<<31 } else { 0 };
                tail = head + 8 + ((units as usize)<<4);
                put(&mut image[0],head,tag); put(&mut image[0],tail,tag);
                head = tail+8;
            }
            put(&mut image[3],24,32);put(&mut image[3],28,tail as u32);
        }
        if matches!(case,"no-move"|"move") {
            for (view,buffer) in image[..3].iter_mut().enumerate() {
                for (i,byte) in buffer.iter_mut().enumerate() {
                    *byte=(0x9b + 59*i + 73*view) as u8;
                }
            }
            let tags:&[i32]=if case=="move" { &[15,-4] } else { &[2,-3,4,-9,5,-8,6,7] };
            let mut head=32;
            let mut tail=0;
            for &tag in tags {
                let units=tag.unsigned_abs();
                let word=if tag<0 {units | (1<<31)} else {units};
                tail=head+8+16*units as usize;
                put(&mut image[0],head,word);
                put(&mut image[0],tail,word);
                head=tail+8;
            }
            put(&mut image[3],24,32);
            put(&mut image[3],28,tail as u32);
        }
        let bucket=match case {
            "free"|"empty"=>0,
            "no-move" if mode!=relocation::PartialMode::Off=>3,
            _=>1,
        };
        println!("fixture {case} mode {mode:?}");
        let expected = exercise(host,&guest,&image,None);
        let result = exercise(host,&guest,&image,Some(bucket));
        assert!(expected==result,"production recorder changed guest output on {case}");
        let args=image[0].len();
        let moves=u32::from_le_bytes(result[args..args+4].try_into().unwrap());
        let expects_move=fragmented || case=="move";
        assert_eq!(moves!=0,expects_move);
        assert_eq!(&result[args+4..args+12],&[1,0,0,0,1,0,0,0]);
        assert_eq!(&result[args+12..args+image[1].len()],&image[1][12..]);
        if !expects_move { assert_eq!(&result[args+image[1].len()..],&image[2]); }
    }
}
