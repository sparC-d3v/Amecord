// discord process + notification helpers

use std::fs;
use std::path::Path;
use std::process::Command;

/// true when some Discord.exe is running (by process list)
pub fn running() -> bool {
    Command::new("tasklist")
        .args(["/FI", "IMAGENAME eq Discord.exe", "/FO", "CSV", "/NH"])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).contains("Discord.exe"))
        .unwrap_or(false)
}

/// true when the exe itself can't be opened for writing (i.e. discord is
/// running *from this file*)
pub fn locked(exe: &Path) -> bool {
    fs::OpenOptions::new().write(true).open(exe).is_err()
}

pub fn kill() {
    let _ = Command::new("taskkill")
        .args(["/F", "/IM", "Discord.exe", "/T"])
        .output();
}

pub fn launch(exe: &Path) {
    let _ = Command::new(exe).spawn();
}

/// wait until the exe file is writable (discord releases its lock a moment
/// after the process tree dies)
pub fn wait_unlock(exe: &Path, tries: u32) -> bool {
    for _ in 0..tries {
        if std::fs::OpenOptions::new()
            .write(true)
            .open(exe)
            .is_ok()
        {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(400));
    }
    false
}

/// windows toast, shows up top right
pub fn toast(title: &str, msg: &str) {
    let script = format!(
        "[Windows.UI.Notifications.ToastNotificationManager,Windows.UI.Notifications,ContentType=WindowsRuntime]|Out-Null;\
$t=[Windows.UI.Notifications.ToastNotificationManager]::GetTemplateContent([Windows.UI.Notifications.ToastTemplateType]::ToastText02);\
$x=$t.GetElementsByTagName('text');\
$x.Item(0).AppendChild($t.CreateTextNode('{}'))|Out-Null;\
$x.Item(1).AppendChild($t.CreateTextNode('{}'))|Out-Null;\
[Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier('{{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}}\\WindowsPowerShell\\v1.0\\powershell.exe').Show([Windows.UI.Notifications.ToastNotification]::new($t))",
        title.replace('\'', "''"),
        msg.replace('\'', "''"),
    );
    let _ = Command::new("powershell")
        .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &script])
        .spawn();
}
