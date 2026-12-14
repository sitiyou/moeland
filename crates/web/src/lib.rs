//! Browser adapter. The caller owns the canvas, files and scheduling.
#![cfg(target_arch = "wasm32")]

use js_sys::Uint8Array;
use moeland_scene::ModelData;
use moeland_viewer::{Capabilities, Controls, Viewer, Viewport};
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
pub fn companions(manifest: &[u8]) -> Result<Vec<String>, JsError> {
    moeland_scene::companions(manifest).map_err(error)
}

#[wasm_bindgen(typescript_custom_section)]
const PARAMETER_TYPE: &str = r#"
export interface Parameter {
    id: string;
    min: number;
    max: number;
    default: number;
    value: number;
    pinned: boolean;
    layers: { tracking: number; motion: number; expression: number; physics: number };
}
export interface Command {
    id:string;
    kind:"motion" | "expression" | "outfit";
    label:string;
    duration?:number;
    looping:boolean;
}
"#;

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
        bundle: Option<Vec<Uint8Array>>,
    ) -> Result<Moeland, JsError> {
        let size = [canvas.width(), canvas.height()];
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::BROWSER_WEBGPU,
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let surface = instance.create_surface(wgpu::SurfaceTarget::Canvas(canvas))?;
        let bundle = bundle.map(|b| b.iter().map(Uint8Array::to_vec).collect::<Vec<_>>());
        let textures: Vec<_> = textures.iter().map(Uint8Array::to_vec).collect();
        let viewer = Viewer::new(
            &instance,
            surface,
            size,
            ModelData {
                bundle: bundle.as_deref(),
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

    pub fn resize(&mut self, width: u32, height: u32, scale: f32) -> Result<(), JsError> {
        self.viewer
            .resize(Viewport {
                logical: [width, height],
                scale,
            })
            .map_err(error)
    }

    pub fn replace(
        &mut self,
        moc: &[u8],
        textures: Vec<Uint8Array>,
        bundle: Option<Vec<Uint8Array>>,
    ) -> Result<(), JsError> {
        let bundle = bundle.map(|b| b.iter().map(Uint8Array::to_vec).collect::<Vec<_>>());
        let textures: Vec<_> = textures.iter().map(Uint8Array::to_vec).collect();
        self.viewer
            .replace(ModelData {
                bundle: bundle.as_deref(),
                moc,
                textures: &textures,
            })
            .map_err(error)?;
        self.controls.reset_view();
        Ok(())
    }

    #[wasm_bindgen(js_name=modelPoint)]
    pub fn model_point(&self, x: f32, y: f32) -> Vec<f32> {
        self.viewer
            .scene()
            .model_point(self.viewer.viewport().logical, self.controls.zoom(), [x, y])
            .to_vec()
    }

    #[wasm_bindgen(unchecked_return_type = "Command[]")]
    pub fn commands(&self) -> Result<JsValue, JsError> {
        serde_wasm_bindgen::to_value(self.viewer.scene().pose().commands())
            .map_err(|e| JsError::new(&e.to_string()))
    }
    pub fn warnings(&self) -> Vec<String> {
        self.viewer.scene().pose().warnings().to_vec()
    }
    #[wasm_bindgen(getter,js_name=hasPhysics)]
    pub fn has_physics(&self) -> bool {
        self.viewer.scene().pose().has_physics()
    }
    /// Omit the ID to cancel the temporary pose.
    pub fn preview(&mut self, id: Option<String>) -> Result<bool, JsError> {
        self.viewer
            .scene_mut()
            .preview(id.as_deref())
            .map_err(error)
    }
    pub fn choose(&mut self, id: &str) -> Result<(), JsError> {
        self.viewer.scene_mut().choose(id).map_err(error)
    }
    #[wasm_bindgen(js_name = clearChoice)]
    pub fn clear_choice(&mut self, kind: &str) -> Result<(), JsError> {
        self.viewer.scene_mut().clear_choice(kind).map_err(error)
    }
    #[wasm_bindgen(getter)]
    pub fn selected(&self) -> Vec<String> {
        self.viewer
            .scene()
            .pose()
            .selected()
            .into_iter()
            .map(str::to_owned)
            .collect()
    }
    pub fn play(&mut self, id: &str, priority: u32) -> Result<(), JsError> {
        self.viewer
            .scene_mut()
            .pose_mut()
            .play(id, priority)
            .map_err(error)
    }
    pub fn stop(&mut self, kind: &str) -> Result<(), JsError> {
        self.viewer.scene_mut().pose_mut().stop(kind).map_err(error)
    }

    /// A detached snapshot, in model order.
    #[wasm_bindgen(unchecked_return_type = "Parameter[]")]
    pub fn parameters(&self) -> Result<JsValue, JsError> {
        serde_wasm_bindgen::to_value(self.viewer.scene().pose().parameters())
            .map_err(|e| JsError::new(&e.to_string()))
    }

    #[wasm_bindgen(js_name = resetParameter)]
    pub fn reset_parameter(&mut self, id: &str) -> Result<(), JsError> {
        self.viewer
            .scene_mut()
            .pose_mut()
            .reset_parameter(id)
            .map_err(error)
    }

    #[wasm_bindgen(getter)]
    pub fn paused(&self) -> bool {
        self.viewer.scene().pose().paused()
    }

    #[wasm_bindgen(setter)]
    pub fn set_paused(&mut self, paused: bool) {
        self.viewer.scene_mut().pose_mut().set_paused(paused);
    }

    #[wasm_bindgen(getter, js_name = needsTick)]
    pub fn needs_tick(&self) -> bool {
        self.viewer.scene().pose().needs_tick() || self.viewer.scene().preview_needs_tick()
    }

    #[wasm_bindgen(getter)]
    pub fn elapsed(&self) -> f64 {
        self.viewer.scene().pose().elapsed()
    }

    #[wasm_bindgen(js_name = lookAt)]
    pub fn look_at(&mut self, x: f32, y: f32) -> Result<(), JsError> {
        self.viewer
            .scene_mut()
            .pose_mut()
            .look_at(x, y)
            .map_err(error)
    }

    /// Host supplies a delta in seconds. True means an automatic value changed.
    pub fn advance(&mut self, seconds: f64) -> Result<bool, JsError> {
        let scene = self.viewer.scene_mut();
        let changed = scene.pose_mut().advance(seconds).map_err(error)?;
        Ok(scene.advance_preview(seconds).map_err(error)? || changed)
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
