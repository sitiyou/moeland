//! Browser adapter. The caller owns the canvas, files and scheduling.
#![cfg(target_arch = "wasm32")]

use js_sys::Uint8Array;
use moeland_scene::ModelData;
use moeland_viewer::{Capabilities, Controls, Viewer};
use wasm_bindgen::prelude::*;
use web_sys::HtmlCanvasElement;

fn error(e: anyhow::Error) -> JsError {
    JsError::new(&format!("{e:#}"))
}

#[wasm_bindgen]
pub fn references(manifest: &[u8]) -> Result<Vec<String>, JsError> {
    moeland_scene::references(manifest).map_err(error)
}

#[wasm_bindgen]
pub struct Moeland {
    viewer: Viewer<'static>,
    controls: Controls,
    builtin_menu: bool,
}

#[wasm_bindgen]
impl Moeland {
    /// Pass the texture bytes in model3.json order. No network requests or DOM listeners.
    pub async fn create(
        canvas: HtmlCanvasElement,
        moc: Vec<u8>,
        textures: Vec<Uint8Array>,
        builtin_menu: bool,
    ) -> Result<Moeland, JsError> {
        let size = [canvas.width(), canvas.height()];
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::BROWSER_WEBGPU,
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let surface = instance.create_surface(wgpu::SurfaceTarget::Canvas(canvas))?;
        let textures: Vec<_> = textures.iter().map(Uint8Array::to_vec).collect();
        let viewer = Viewer::new(
            &instance,
            surface,
            size,
            ModelData {
                moc: &moc,
                textures: &textures,
            },
            Capabilities {
                can_quit: false,
                builtin_menu,
            },
        )
        .await
        .map_err(error)?;
        Ok(Self {
            viewer,
            controls: Controls::default(),
            builtin_menu,
        })
    }

    pub fn resize(&mut self, width: u32, height: u32) -> Result<(), JsError> {
        self.viewer.resize(width, height).map_err(error)
    }

    #[wasm_bindgen(js_name = setParameter)]
    pub fn set_parameter(&mut self, id: &str, value: f32) -> Result<(), JsError> {
        self.viewer
            .scene_mut()
            .set_parameter(id, value)
            .map_err(error)
    }

    #[wasm_bindgen(js_name = checkDevice)]
    pub fn check_device(&self) -> Result<(), JsError> {
        self.viewer.check_device().map_err(error)
    }

    pub fn draw(&mut self) -> Result<(), JsError> {
        self.viewer.draw(&mut self.controls).map_err(error)
    }

    #[wasm_bindgen(getter)]
    pub fn zoom(&self) -> f32 {
        self.controls.zoom()
    }

    pub fn scroll(&mut self, up: bool) {
        self.controls.scroll(up);
    }

    pub fn menu(&mut self, x: f32, y: f32) -> Result<(), JsError> {
        if !self.builtin_menu {
            return Err(JsError::new("built-in menu disabled"));
        }
        self.controls.menu(x, y);
        Ok(())
    }

    #[wasm_bindgen(getter, js_name = menuOpen)]
    pub fn menu_open(&self) -> bool {
        self.controls.is_open()
    }

    pub fn pointer(&mut self, x: f32, y: f32, pressed: Option<bool>) {
        self.controls.pointer(x, y, pressed);
    }
}
