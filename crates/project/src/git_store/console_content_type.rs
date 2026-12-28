use git::console::GitConsoleContentType;
use rpc::proto;

pub(super) fn console_content_type_to_proto(content_type: GitConsoleContentType) -> i32 {
    match content_type {
        GitConsoleContentType::NormalOutput => proto::GitConsoleContentType::NormalOutput as i32,
        GitConsoleContentType::ErrorOutput => proto::GitConsoleContentType::ErrorOutput as i32,
        GitConsoleContentType::SystemOutput => proto::GitConsoleContentType::SystemOutput as i32,
        GitConsoleContentType::CommandOutput => proto::GitConsoleContentType::CommandOutput as i32,
    }
}

pub(super) fn console_content_type_from_proto(
    content_type: proto::GitConsoleContentType,
) -> GitConsoleContentType {
    match content_type {
        proto::GitConsoleContentType::NormalOutput => GitConsoleContentType::NormalOutput,
        proto::GitConsoleContentType::ErrorOutput => GitConsoleContentType::ErrorOutput,
        proto::GitConsoleContentType::SystemOutput => GitConsoleContentType::SystemOutput,
        proto::GitConsoleContentType::CommandOutput => GitConsoleContentType::CommandOutput,
    }
}
