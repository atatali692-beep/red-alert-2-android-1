pub mod audio;
pub mod cameo;
pub mod csf;
pub mod ini;
pub mod inspector;
pub mod lzo;
pub mod map_renderer;
pub mod mix;
pub mod pal;
pub mod shp;
pub mod sim;
pub mod tmp;
pub mod vxl;

pub fn inspect_dir_json(path: &str) -> String {
    let report = inspector::inspect_directory(path);
    serde_json::to_string(&report)
        .unwrap_or_else(|e| format!(r#"{{"error":"JSON serialization failed: {e}"}}"#))
}

#[cfg(target_os = "android")]
mod android_jni {
    use super::audio::{decode_audio_entry_to_wav, list_available_audio};
    use super::cameo::decode_cameo_icon;
    use super::inspect_dir_json;
    use super::map_renderer::{decode_sprite, render_map};
    use super::sim;
    use super::vxl::{list_available_voxels, render_voxel_from_assets};
    use jni::objects::{JClass, JString};
    use jni::sys::{jboolean, jbyteArray, jfloat, jint, jlong, jstring, JNI_FALSE, JNI_TRUE};
    use jni::JNIEnv;

    /// Packs [u32 width_le, u32 height_le, u32 extra_le, rgba_bytes...] into a single byte array.
    fn pack_image_payload(env: &mut JNIEnv, w: u32, h: u32, extra: u32, rgba: &[u8]) -> jbyteArray {
        let mut payload = Vec::with_capacity(12 + rgba.len());
        payload.extend_from_slice(&w.to_le_bytes());
        payload.extend_from_slice(&h.to_le_bytes());
        payload.extend_from_slice(&extra.to_le_bytes());
        payload.extend_from_slice(rgba);
        env.byte_array_from_slice(&payload)
            .map(|arr| arr.into_raw())
            .unwrap_or(std::ptr::null_mut())
    }

    fn pack_meta_image_payload(
        env: &mut JNIEnv,
        w: u32,
        h: u32,
        meta_json: &str,
        rgba: &[u8],
    ) -> jbyteArray {
        let meta_bytes = meta_json.as_bytes();
        let mut payload = Vec::with_capacity(12 + meta_bytes.len() + rgba.len());
        payload.extend_from_slice(&w.to_le_bytes());
        payload.extend_from_slice(&h.to_le_bytes());
        payload.extend_from_slice(&(meta_bytes.len() as u32).to_le_bytes());
        payload.extend_from_slice(meta_bytes);
        payload.extend_from_slice(rgba);
        env.byte_array_from_slice(&payload)
            .map(|arr| arr.into_raw())
            .unwrap_or(std::ptr::null_mut())
    }

    fn read_jstring(env: &mut JNIEnv, s: &JString) -> Option<String> {
        env.get_string(s).ok().map(|js| js.into())
    }

    fn new_jstring(env: &mut JNIEnv, s: String) -> jstring {
        env.new_string(s)
            .map(|js| js.into_raw())
            .unwrap_or(std::ptr::null_mut())
    }

    #[no_mangle]
    pub extern "system" fn Java_com_reborn_ra2_NativeBridge_inspectAssets(
        mut env: JNIEnv,
        _class: JClass,
        asset_dir: JString,
    ) -> jstring {
        let Some(dir_str) = read_jstring(&mut env, &asset_dir) else {
            return new_jstring(&mut env, r#"{"error":"Invalid path string"}"#.to_string());
        };
        let json = inspect_dir_json(&dir_str);
        new_jstring(&mut env, json)
    }

    #[no_mangle]
    pub extern "system" fn Java_com_reborn_ra2_NativeBridge_renderMapRgba(
        mut env: JNIEnv,
        _class: JClass,
        asset_dir: JString,
        map_name: JString,
        max_width: jint,
    ) -> jbyteArray {
        let (Some(dir), Some(map)) = (
            read_jstring(&mut env, &asset_dir),
            read_jstring(&mut env, &map_name),
        ) else {
            return std::ptr::null_mut();
        };

        match render_map(&dir, &map, max_width.max(256) as usize) {
            Ok(img) => {
                let meta_json = serde_json::to_string(&img.metadata).unwrap_or_default();
                pack_meta_image_payload(&mut env, img.width, img.height, &meta_json, &img.rgba)
            }
            Err(err) => {
                let meta = format!(r#"{{"error":"{}"}}"#, err.replace('"', "'"));
                pack_meta_image_payload(&mut env, 0, 0, &meta, &[])
            }
        }
    }

    #[no_mangle]
    pub extern "system" fn Java_com_reborn_ra2_NativeBridge_decodeSpriteRgba(
        mut env: JNIEnv,
        _class: JClass,
        asset_dir: JString,
        shp_name: JString,
        pal_name: JString,
        frame_index: jint,
    ) -> jbyteArray {
        let (Some(dir), Some(shp), Some(pal)) = (
            read_jstring(&mut env, &asset_dir),
            read_jstring(&mut env, &shp_name),
            read_jstring(&mut env, &pal_name),
        ) else {
            return std::ptr::null_mut();
        };

        match decode_sprite(&dir, &shp, &pal, frame_index.max(0) as usize) {
            Ok(img) => pack_image_payload(&mut env, img.width, img.height, img.frame_count, &img.rgba),
            Err(_) => std::ptr::null_mut(),
        }
    }

    #[no_mangle]
    pub extern "system" fn Java_com_reborn_ra2_NativeBridge_listVoxels(
        mut env: JNIEnv,
        _class: JClass,
        asset_dir: JString,
    ) -> jstring {
        let Some(dir) = read_jstring(&mut env, &asset_dir) else {
            return new_jstring(&mut env, "[]".to_string());
        };
        let json = match list_available_voxels(&dir) {
            Ok(list) => serde_json::to_string(&list).unwrap_or_else(|_| "[]".to_string()),
            Err(_) => "[]".to_string(),
        };
        new_jstring(&mut env, json)
    }

    #[no_mangle]
    pub extern "system" fn Java_com_reborn_ra2_NativeBridge_renderVoxelRgba(
        mut env: JNIEnv,
        _class: JClass,
        asset_dir: JString,
        vxl_name: JString,
        pal_name: JString,
        body_facing: jint,
        turret_facing: jint,
        house_name: JString,
        zoom: jfloat,
        width: jint,
        height: jint,
    ) -> jbyteArray {
        let (Some(dir), Some(vxl), Some(pal), Some(house)) = (
            read_jstring(&mut env, &asset_dir),
            read_jstring(&mut env, &vxl_name),
            read_jstring(&mut env, &pal_name),
            read_jstring(&mut env, &house_name),
        ) else {
            return std::ptr::null_mut();
        };

        match render_voxel_from_assets(
            &dir,
            &vxl,
            &pal,
            body_facing.max(0) as u32,
            turret_facing.max(0) as u32,
            &house,
            zoom,
            width.max(128) as u32,
            height.max(128) as u32,
        ) {
            Ok(out) => {
                let meta_json = serde_json::to_string(&out.metadata).unwrap_or_default();
                pack_meta_image_payload(&mut env, out.width, out.height, &meta_json, &out.rgba)
            }
            Err(err) => {
                let meta = format!(r#"{{"error":"{}"}}"#, err.replace('"', "'"));
                pack_meta_image_payload(&mut env, 0, 0, &meta, &[])
            }
        }
    }

    #[no_mangle]
    pub extern "system" fn Java_com_reborn_ra2_NativeBridge_simStart(
        mut env: JNIEnv,
        _class: JClass,
        asset_dir: JString,
        map_width: jint,
        map_height: jint,
        seed: jlong,
    ) -> jstring {
        let Some(dir) = read_jstring(&mut env, &asset_dir) else {
            return new_jstring(&mut env, r#"{"error":"Invalid asset dir"}"#.to_string());
        };
        let json = sim::global_start(&dir, map_width, map_height, seed as u64);
        new_jstring(&mut env, json)
    }

    #[no_mangle]
    pub extern "system" fn Java_com_reborn_ra2_NativeBridge_simStep(
        mut env: JNIEnv,
        _class: JClass,
        ticks: jint,
    ) -> jstring {
        let json = sim::global_step(ticks);
        new_jstring(&mut env, json)
    }

    #[no_mangle]
    pub extern "system" fn Java_com_reborn_ra2_NativeBridge_simCommand(
        mut env: JNIEnv,
        _class: JClass,
        cmd_json: JString,
    ) -> jboolean {
        let Some(cmd) = read_jstring(&mut env, &cmd_json) else {
            return JNI_FALSE;
        };
        if sim::global_command(&cmd) {
            JNI_TRUE
        } else {
            JNI_FALSE
        }
    }

    #[no_mangle]
    pub extern "system" fn Java_com_reborn_ra2_NativeBridge_simRenderRgba(
        mut env: JNIEnv,
        _class: JClass,
        width: jint,
        height: jint,
        selected_csv: JString,
    ) -> jbyteArray {
        let sel = read_jstring(&mut env, &selected_csv).unwrap_or_default();
        match sim::global_render(width.max(256) as u32, height.max(160) as u32, &sel) {
            Some((w, h, rgba)) => pack_image_payload(&mut env, w, h, 0, &rgba),
            None => std::ptr::null_mut(),
        }
    }

    #[no_mangle]
    pub extern "system" fn Java_com_reborn_ra2_NativeBridge_simStop(
        _env: JNIEnv,
        _class: JClass,
    ) {
        sim::global_stop();
    }

    #[no_mangle]
    pub extern "system" fn Java_com_reborn_ra2_NativeBridge_simStartMap(
        mut env: JNIEnv,
        _class: JClass,
        asset_dir: JString,
        map_name: JString,
        seed: jlong,
    ) -> jstring {
        let (Some(dir), Some(map)) = (
            read_jstring(&mut env, &asset_dir),
            read_jstring(&mut env, &map_name),
        ) else {
            return new_jstring(&mut env, r#"{"error":"Invalid args"}"#.to_string());
        };
        let json = sim::global_start_on_map(&dir, &map, seed as u64);
        new_jstring(&mut env, json)
    }

    #[no_mangle]
    pub extern "system" fn Java_com_reborn_ra2_NativeBridge_simRenderMinimapRgba(
        mut env: JNIEnv,
        _class: JClass,
        width: jint,
        height: jint,
        selected_csv: JString,
    ) -> jbyteArray {
        let sel = read_jstring(&mut env, &selected_csv).unwrap_or_default();
        match sim::global_render_minimap(width.max(64) as u32, height.max(64) as u32, &sel) {
            Some((w, h, rgba)) => pack_image_payload(&mut env, w, h, 0, &rgba),
            None => std::ptr::null_mut(),
        }
    }

    #[no_mangle]
    pub extern "system" fn Java_com_reborn_ra2_NativeBridge_listAudio(
        mut env: JNIEnv,
        _class: JClass,
        asset_dir: JString,
    ) -> jstring {
        let Some(dir) = read_jstring(&mut env, &asset_dir) else {
            return new_jstring(&mut env, "[]".to_string());
        };
        let json = serde_json::to_string(&list_available_audio(&dir))
            .unwrap_or_else(|_| "[]".to_string());
        new_jstring(&mut env, json)
    }

    #[no_mangle]
    pub extern "system" fn Java_com_reborn_ra2_NativeBridge_decodeAudioWav(
        mut env: JNIEnv,
        _class: JClass,
        asset_dir: JString,
        source: JString,
        entry_name: JString,
    ) -> jbyteArray {
        let (Some(dir), Some(src), Some(name)) = (
            read_jstring(&mut env, &asset_dir),
            read_jstring(&mut env, &source),
            read_jstring(&mut env, &entry_name),
        ) else {
            return std::ptr::null_mut();
        };
        match decode_audio_entry_to_wav(&dir, &src, &name) {
            Ok(wav) => env
                .byte_array_from_slice(&wav)
                .map(|arr| arr.into_raw())
                .unwrap_or(std::ptr::null_mut()),
            Err(_) => std::ptr::null_mut(),
        }
    }

    #[no_mangle]
    pub extern "system" fn Java_com_reborn_ra2_NativeBridge_decodeCameoRgba(
        mut env: JNIEnv,
        _class: JClass,
        asset_dir: JString,
        icon_name: JString,
    ) -> jbyteArray {
        let (Some(dir), Some(icon)) = (
            read_jstring(&mut env, &asset_dir),
            read_jstring(&mut env, &icon_name),
        ) else {
            return std::ptr::null_mut();
        };
        match decode_cameo_icon(&dir, &icon) {
            Ok(img) => pack_image_payload(&mut env, img.width, img.height, 0, &img.rgba),
            Err(_) => std::ptr::null_mut(),
        }
    }
}
