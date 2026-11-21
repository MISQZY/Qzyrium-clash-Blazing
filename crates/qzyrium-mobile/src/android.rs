#[cfg(target_os = "android")]
use jni::objects::{JClass, JString};
#[cfg(target_os = "android")]
use jni::sys::{jint, jstring};
#[cfg(target_os = "android")]
use jni::JNIEnv;
#[cfg(target_os = "android")]
use qzyrium_core::{convert_subscription, ActiveConfigBuilder};

#[cfg(target_os = "android")]
#[no_mangle]
pub unsafe extern "C" fn Java_com_qzyrium_vpn_NativeCore_convertSubscription(
    mut env: JNIEnv,
    _: JClass,
    input: JString,
) -> jstring {
    let input_str: String = match env.get_string(&input) {
        Ok(s) => s.into(),
        Err(_) => return std::ptr::null_mut(),
    };

    match convert_subscription(&input_str) {
        Ok(converted) => match env.new_string(converted) {
            Ok(output) => output.into_raw(),
            Err(_) => std::ptr::null_mut(),
        },
        Err(_) => std::ptr::null_mut(),
    }
}

#[cfg(target_os = "android")]
#[no_mangle]
pub unsafe extern "C" fn Java_com_qzyrium_vpn_NativeCore_buildConfig(
    mut env: JNIEnv,
    _: JClass,
    profile_yaml: JString,
    mixed_port: jint,
    controller_port: jint,
) -> jstring {
    let yaml_str: String = match env.get_string(&profile_yaml) {
        Ok(s) => s.into(),
        Err(_) => return std::ptr::null_mut(),
    };

    let builder = ActiveConfigBuilder::new(mixed_port as u16, controller_port as u16, None, true);
    match builder.render(&yaml_str) {
        Ok(rendered) => match env.new_string(rendered) {
            Ok(output) => output.into_raw(),
            Err(_) => std::ptr::null_mut(),
        },
        Err(_) => std::ptr::null_mut(),
    }
}
