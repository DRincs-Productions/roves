//! MCP `processes`: Chromium's process and task list with CPU and memory, read through CEF's
//! task manager (`CefTaskManager`, `cef/libcef/browser/task_manager_impl.cc`), the same data
//! Chrome's task manager window shows. Shared by the three players through `#[path]`.
//!
//! The task manager answers only on CEF's UI thread ("Returns nullptr if the method was called
//! from the incorrect thread"). On Windows CEF runs its own UI thread
//! (`multi_threaded_message_loop`), on macOS and Linux the UI thread is the players' main
//! loop; posting a task to `TID_UI` covers both, and the reply arrives through the bridge's
//! ordinary [`crate::mcp::Reply`].
//!
//! The first sample after the task manager starts observing has no CPU value yet (Chromium
//! computes CPU from the difference between two refreshes); a later call has it.
//!
//! The Roves CEF without Chrome (the Windows package) has its own `CefTaskManager`
//! (`cef/libcef/browser/roves/roves_task_manager.cc`): one task per process, the process ID as
//! task ID, CPU and GPU memory unknown (`null`) in the first call.

use std::sync::{Arc, Mutex};

use cef::{ImplTaskManager, TaskInfo, ThreadId, post_task, task_manager_get};
use serde_json::{Value, json};

/// Chromium's name for a task type (`cef_task_type_t`).
pub(crate) fn task_type_name(raw: i32) -> &'static str {
    match raw {
        1 => "browser",
        2 => "gpu",
        3 => "zygote",
        4 => "utility",
        5 => "renderer",
        6 => "extension",
        7 => "guest",
        9 => "sandbox_helper",
        10 => "dedicated_worker",
        11 => "shared_worker",
        12 => "service_worker",
        _ => "unknown",
    }
}

/// One task as JSON. Memory in bytes; `cpu_percent` is CPU usage of the process since the
/// previous refresh, summed over cores (100 = one core busy), `null` until known.
pub(crate) fn task_json(
    id: i64,
    type_raw: i32,
    title: &str,
    cpu_usage: f64,
    memory: i64,
    gpu_memory: i64,
    gpu_memory_inflated: bool,
) -> Value {
    json!({
        "id": id,
        "type": task_type_name(type_raw),
        "title": title,
        "cpu_percent": (cpu_usage.is_finite() && cpu_usage >= 0.0).then_some(cpu_usage),
        "memory_bytes": (memory >= 0).then_some(memory),
        "gpu_memory_bytes": (gpu_memory >= 0).then_some(gpu_memory),
        "gpu_memory_inflated": gpu_memory_inflated,
    })
}

/// Reads every task. Must run on CEF's UI thread.
fn collect() -> Result<Value, String> {
    let manager =
        task_manager_get().ok_or_else(|| "the task manager is not available".to_owned())?;
    let count = manager.tasks_count();
    let mut ids = vec![0_i64; count];
    if count > 0 && manager.task_ids_list(Some(&mut ids)) == 0 {
        return Err("the task list could not be read".to_owned());
    }
    let tasks: Vec<Value> = ids.iter().filter_map(|&id| task(&manager, id)).collect();
    Ok(json!({ "tasks": tasks }))
}

/// One task through CEF's C function. cef-rs (154.5, still in 156.7)
/// `ImplTaskManager::task_info` hands CEF a temporary copy of the `TaskInfo` and never copies
/// it back, so the caller's struct keeps its defaults (id 0, type unknown, empty title):
/// TODO.md has the upstream issue. The C call fills `cef_task_info_t` directly.
fn task(manager: &cef::TaskManager, id: i64) -> Option<Value> {
    let raw = manager.get_raw();
    let mut info: cef::sys::_cef_task_info_t = TaskInfo::default().into();
    // SAFETY: `raw` is the task manager CEF returned on this (UI) thread and stays alive while
    // `manager` holds its reference; `info` is a zeroed `cef_task_info_t` with its `size` set,
    // which `get_task_info` fills.
    let ok = unsafe { (*raw).get_task_info.map(|f| f(raw, id, &mut info))? };
    let title = cef::CefString::from(&info.title as *const _).to_string();
    // SAFETY: CEF allocated the title (or left it empty); clearing frees it once.
    unsafe { cef::sys::cef_string_utf16_clear(&mut info.title) };
    (ok != 0).then(|| {
        task_json(
            info.id,
            info.type_ as i32,
            &title,
            info.cpu_usage,
            info.memory,
            info.gpu_memory,
            info.is_gpu_memory_inflated != 0,
        )
    })
}

type Answer = Box<dyn FnOnce(Result<Value, String>) + Send>;

/// The CEF task posted to the UI thread. In its own module: `wrap_task!` needs cef-rs's
/// traits in scope, and cef's `Value` would clash with `serde_json::Value`.
mod task {
    use std::sync::{Arc, Mutex};

    use cef::*;

    use super::{Answer, collect};

    wrap_task! {
        pub(super) struct CollectTask {
            answer: Arc<Mutex<Option<Answer>>>,
        }

        impl Task {
            fn execute(&self) {
                let answer = self
                    .answer
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .take();
                if let Some(answer) = answer {
                    answer(collect());
                }
            }
        }
    }
}

/// Reads the task list on CEF's UI thread and hands the result to `answer` there. If the
/// task cannot be posted, `answer` gets an error at once.
pub(crate) fn request(answer: impl FnOnce(Result<Value, String>) + Send + 'static) {
    let slot: Arc<Mutex<Option<Answer>>> = Arc::new(Mutex::new(Some(Box::new(answer))));
    let mut task = task::CollectTask::new(slot.clone());
    if post_task(ThreadId::UI, Some(&mut task)) == 0 {
        let answer = slot
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        if let Some(answer) = answer {
            answer(Err("CEF refused the task (UI thread not running)".to_owned()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_types_have_names() {
        assert_eq!(task_type_name(1), "browser");
        assert_eq!(task_type_name(2), "gpu");
        assert_eq!(task_type_name(5), "renderer");
        assert_eq!(task_type_name(42), "unknown");
    }

    #[test]
    fn unknown_values_are_null() {
        let task = task_json(7, 5, "Tab: game", -1.0, -1, -1, false);
        assert_eq!(task["type"], "renderer");
        assert!(task["cpu_percent"].is_null());
        assert!(task["memory_bytes"].is_null());
        let task = task_json(7, 5, "Tab: game", 12.5, 1024, 2048, true);
        assert_eq!(task["cpu_percent"], 12.5);
        assert_eq!(task["memory_bytes"], 1024);
        assert_eq!(task["gpu_memory_inflated"], true);
    }
}
