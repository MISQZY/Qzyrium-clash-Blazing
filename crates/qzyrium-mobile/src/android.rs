#[cfg(target_os = "android")]
use jni::objects::{JClass, JString};
#[cfg(target_os = "android")]
use jni::sys::{jint, jstring};
#[cfg(target_os = "android")]
use jni::JNIEnv;
#[cfg(target_os = "android")]
use qzyrium_core::{convert_subscription, ActiveConfigBuilder};

#[cfg(target_os = "android")]
/// # Safety
/// The JVM must supply a valid JNI environment and local references for this call.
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
/// # Safety
/// The JVM must supply a valid JNI environment and local references for this call.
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

    let Some((mixed, controller)) = checked_ports(mixed_port, controller_port) else {
        return std::ptr::null_mut();
    };
    let builder = ActiveConfigBuilder::new(mixed, controller, None, true);
    match builder.render(&yaml_str) {
        Ok(rendered) => match env.new_string(rendered) {
            Ok(output) => output.into_raw(),
            Err(_) => std::ptr::null_mut(),
        },
        Err(_) => std::ptr::null_mut(),
    }
}

#[cfg(any(test, target_os = "android"))]
fn checked_ports(mixed: i32, controller: i32) -> Option<(u16, u16)> {
    let ports = (u16::try_from(mixed).ok()?, u16::try_from(controller).ok()?);
    (ports.0 != 0 && ports.1 != 0).then_some(ports)
}

#[test]
fn jni_port_range() {
    assert_eq!(checked_ports(1, 65535), Some((1, 65535)));
    for invalid in [-1, 0, 65536, 65537] {
        assert_eq!(checked_ports(invalid, 9095), None);
        assert_eq!(checked_ports(7890, invalid), None);
    }
}
