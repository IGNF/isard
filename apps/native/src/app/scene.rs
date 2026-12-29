//! iOS's scene lifecycle (`UIScene`). An app built with the SDK of iOS 27 that does not adopt it is stopped at launch
//! (Apple's technical note TN3187: "In the next major release following iOS 26, UIScene lifecycle will be required when
//! building with the latest SDK; otherwise, your app won't launch"). winit
//! 0.30 opens its window without a scene (`initWithFrame:`), so the app declares one scene in its `Info.plist`
//! (`UIApplicationSceneManifest`, `scripts/build/ios-app.ts`) whose delegate is the class registered here: when the
//! scene connects, the window winit made is given to it and shown. Either may come first (the window opens at
//! `resumed`, the scene connects after the launch), the second one attaches them.

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, AnyProtocol, ClassBuilder, NSObject, Sel};
use objc2::{ClassType, msg_send, sel};
use std::cell::RefCell;

/// The scene delegate's class, as the `Info.plist` names it (`UISceneDelegateClassName`)
pub const DELEGATE: &std::ffi::CStr = c"IsardSceneDelegate";

thread_local! {
    /// The scene connected, and winit's window, kept for the app's life
    static SCENE: RefCell<Option<Retained<AnyObject>>> = const { RefCell::new(None) };
    static WINDOW: RefCell<Option<Retained<AnyObject>>> = const { RefCell::new(None) };
}

/// Registers the scene delegate's class, before `UIApplicationMain` reads the `Info.plist` (once: a second call does
/// nothing)
pub fn register() {
    let Some(mut builder) = ClassBuilder::new(DELEGATE, NSObject::class()) else {
        return;
    };

    if let Some(protocol) = AnyProtocol::get(c"UIWindowSceneDelegate") {
        builder.add_protocol(protocol);
    }

    // SAFETY: the method's signature is `scene:willConnectToSession:options:`'s (three objects, no result)
    unsafe {
        builder.add_method(
            sel!(scene:willConnectToSession:options:),
            will_connect as unsafe extern "C-unwind" fn(_, _, _, _, _),
        );
    }
    builder.register();
}

/// `UIWindowSceneDelegate`'s `scene:willConnectToSession:options:`: the scene kept, given winit's window if it is open
unsafe extern "C-unwind" fn will_connect(
    _this: &NSObject,
    _cmd: Sel,
    scene: &AnyObject,
    _session: &AnyObject,
    _options: &AnyObject,
) {
    // SAFETY: the scene UIKit passes, alive: retained to be kept
    let scene = unsafe { Retained::retain(std::ptr::from_ref(scene).cast_mut()) };

    SCENE.with_borrow_mut(|kept| *kept = scene);
    attach();
}

/// winit's window, from its view (a `UIView`): given to the scene if it has connected
pub fn window_opened(view: &AnyObject) {
    // SAFETY: a UIView's `window`, its UIWindow (winit's, the view its controller's)
    let window: Option<Retained<AnyObject>> = unsafe { msg_send![view, window] };

    WINDOW.with_borrow_mut(|kept| *kept = window);
    attach();
}

/// The window given to the scene and shown, once both are there
fn attach() {
    let scene = SCENE.with_borrow(Clone::clone);
    let window = WINDOW.with_borrow(Clone::clone);

    if let (Some(scene), Some(window)) = (scene, window) {
        // SAFETY: a UIWindow's `windowScene` set to a UIWindowScene, on the main thread (UIKit's callbacks, winit's
        // `resumed`)
        unsafe {
            let _: () = msg_send![&*window, setWindowScene: &*scene];
            let _: () = msg_send![&*window, makeKeyAndVisible];
        }
    }
}
