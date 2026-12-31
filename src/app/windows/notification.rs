use std::sync::Mutex;

use windows::Data::Xml::Dom::XmlDocument;
use windows::Foundation::TypedEventHandler;
use windows::UI::Notifications::{ToastNotification, ToastNotificationManager};
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, REG_SZ, RegSetKeyValueW};
use windows::core::{HSTRING, Result, h, w};

use crate::errors::report;
use crate::session::{Session, with_session};

/// Kept, because Windows forgets who to tell about a click otherwise.
static SHOWN: Mutex<Option<ToastNotification>> = Mutex::new(None);

/// Stays until it is answered, and opens the window when it is chosen.
pub fn notify(title: &str, message: &str) {
    report("notification", show(title, message));
}

fn show(title: &str, message: &str) -> Result<()> {
    introduce_program()?;
    let contents = XmlDocument::new()?;
    contents.LoadXml(&HSTRING::from(format!(
        r#"<toast scenario="reminder">
            <visual><binding template="ToastGeneric"><text>{title}</text><text>{message}</text></binding></visual>
            <actions><action content="Open Adrenaline" arguments="open"/><action content="Later" arguments="later" activationType="system"/></actions>
        </toast>"#
    )))?;
    let toast = ToastNotification::CreateToastNotification(&contents)?;
    toast.Activated(&TypedEventHandler::new(|_, _| {
        with_session(Session::show_window);
        Ok(())
    }))?;
    ToastNotificationManager::CreateToastNotifierWithId(h!("Adrenaline"))?.Show(&toast)?;
    if let Ok(mut shown) = SHOWN.lock() {
        *shown = Some(toast);
    }
    Ok(())
}

/// Windows only shows notifications of programs it knows by name.
fn introduce_program() -> Result<()> {
    let name: Vec<u16> = "Adrenaline\0".encode_utf16().collect();
    // SAFETY: the name ends with a zero, and its length in bytes is given.
    unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Classes\AppUserModelId\Adrenaline"),
            w!("DisplayName"),
            REG_SZ.0,
            Some(name.as_ptr().cast()),
            size_of_val(name.as_slice()) as u32,
        )
        .ok()
    }
}
