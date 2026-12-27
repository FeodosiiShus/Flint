use futures::channel::oneshot;
use gpui::{App, Window};

use super::{error_output, notify};
use crate::branch_operations::new_branch_dialog::NewBranchRequest;
use crate::branch_operations::{BranchContext, BranchNotice};
use crate::merge_tool::conflict_resolution::labels::short_hash;

pub(super) fn create_branch(
    context: BranchContext,
    request: NewBranchRequest,
    start_point: String,
    window: &mut Window,
    cx: &mut App,
    completion: oneshot::Sender<anyhow::Result<()>>,
) {
    let short = short_hash(&start_point);
    let NewBranchRequest {
        name,
        checkout,
        overwrite,
    } = request;
    let receiver = context.repository.update(cx, |repository, _| {
        repository.create_branch_at(name.clone(), start_point, checkout, overwrite)
    });
    window
        .spawn(cx, async move |cx| {
            let result = match receiver.await {
                Ok(Ok(())) if checkout => {
                    notify(
                        &context,
                        BranchNotice::info(format!("Checked out new branch {name} from {short}")),
                        cx,
                    );
                    Ok(())
                }
                Ok(Ok(())) => {
                    notify(
                        &context,
                        BranchNotice::info(format!("Branch {name} was created")),
                        cx,
                    );
                    Ok(())
                }
                Ok(Err(error)) => {
                    let message = error_output(&error);
                    notify(
                        &context,
                        BranchNotice::error(message.clone())
                            .title(format!("Could not create new branch {name}")),
                        cx,
                    );
                    Err(anyhow::anyhow!(message))
                }
                Err(_) => Err(anyhow::anyhow!("The git operation was cancelled")),
            };
            completion.send(result).ok();
        })
        .detach();
}
