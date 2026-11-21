pub mod background_tasks;
pub mod events;
pub mod ipc_dispatcher;
pub mod process_job;
pub mod process_manager;
pub mod protocol;
pub mod sys_proxy;

pub use events::AppEvent;
pub use ipc_dispatcher::IpcDispatcher;
pub use process_job::ensure_child_job;
pub use process_manager::MihomoSupervisor;
pub use sys_proxy::DesktopSysProxy;
