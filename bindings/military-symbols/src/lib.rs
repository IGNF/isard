//! The military symbols module (`isard_military_symbols_bg.wasm`): `isard-layers`' `defense::symbols` exposed to
//! JavaScript, a symbol of MIL-STD-2525 or APP-6 drawn as an image from its code without a JavaScript symbol
//! library. A file of its own, since it holds the symbols' definitions (about 2.3 MB of tables) and a rasterizer no
//! other map needs: to be loaded with the first symbol a map draws. Only the JavaScript boundary is here.

use isard_layers::defense::symbols;
use wasm_bindgen::prelude::*;

/// The image of a symbol from its code (`SFGPUCI----D---` in letters, `10031000151211000000` in digits), `size`
/// being milsymbol's (a frame's icon is `size` pixels across, the image is larger): its `width` and `height` in
/// pixels, its `rgba` pixels row by row from the top (not premultiplied, ready for an `ImageData`), and where the
/// symbol stands in it (`anchorX`, `anchorY`, pixels from the top left corner: the middle of the frame, or the foot
/// of a headquarters' staff). Undefined for a code not drawn (`crates/domain/layers/README.md` says which are)
#[wasm_bindgen(
    js_name = symbolImage,
    unchecked_return_type = "{ width: number; height: number; anchorX: number; anchorY: number; rgba: Uint8ClampedArray<ArrayBuffer> } | undefined"
)]
#[must_use]
pub fn symbol_image(sidc: &str, size: f64) -> JsValue {
    let Some(image) = symbols::image(sidc, size) else {
        return JsValue::UNDEFINED;
    };
    let object = js_sys::Object::new();
    let fields = [
        ("width", JsValue::from(image.width)),
        ("height", JsValue::from(image.height)),
        ("anchorX", JsValue::from(image.anchor[0])),
        ("anchorY", JsValue::from(image.anchor[1])),
        ("rgba", js_sys::Uint8ClampedArray::from(image.rgba.as_slice()).into()),
    ];

    for (key, value) in fields {
        // Setting a field of a plain object made here does not fail
        let _ = js_sys::Reflect::set(&object, &JsValue::from_str(key), &value);
    }

    object.into()
}
