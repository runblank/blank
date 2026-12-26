//! Asking Blank's Cloud service for the pass a line to a machine shows.

use std::{future::Future, pin::Pin};

use blank_account::{Cloud, CloudError, KeptAccount, Service};

use crate::line::{PassAnswer, Passes, Place, Reason};
use crate::sign_in::{Callback, Catcher};

/// Gives a line the next place and pass to open to a workspace on Cloud. It uses the kept
/// account's access token and renews it once when the service refuses it.
pub struct CloudPasses {
    /// The Cloud workspace the line opens.
    workspace: String,
    /// The account this computer keeps while it is used with Cloud.
    kept: KeptAccount,
    /// The sign-in service the kept account renews with.
    service: Service,
    /// The Cloud service to ask.
    cloud: Cloud,
}

impl CloudPasses {
    /// Gives passes to `workspace` from `cloud`, for `kept`, renewing through `service`.
    pub fn new(workspace: String, kept: KeptAccount, service: Service, cloud: Cloud) -> Self {
        Self {
            workspace,
            kept,
            service,
            cloud,
        }
    }
}

impl Passes for CloudPasses {
    fn next(&mut self) -> Pin<Box<dyn Future<Output = PassAnswer> + Send + '_>> {
        Box::pin(async move {
            let pass = match self
                .cloud
                .pass_kept(&self.kept, &self.service, &self.workspace)
                .await
            {
                Ok(pass) => pass,
                Err(error) => return refusal(error),
            };
            PassAnswer::Place(Place {
                address: pass.address,
                cookie: pass.cookie,
                pass: pass.pass,
                ends: pass.ends,
            })
        })
    }
}

/// What the line is to make of a Cloud service refusal.
fn refusal(error: CloudError) -> PassAnswer {
    match error {
        CloudError::SignInAgain => PassAnswer::Stop(Reason::SignInAgain),
        CloudError::NoWorkspace => PassAnswer::Stop(Reason::NoWorkspace),
        CloudError::Closed => PassAnswer::Stop(Reason::Closed),
        CloudError::Starting { retry_after } => PassAnswer::Starting {
            seconds: retry_after,
        },
        CloudError::Unreachable | CloudError::SlowDown { .. } | CloudError::Other => {
            PassAnswer::Unreachable
        }
    }
}

/// Runs `future` on a Tokio runtime of its own on the calling thread. Call it from a
/// background task, never from the window's thread.
pub fn block_on<F: Future>(future: F) -> F::Output {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("start the runtime for a Cloud call");
    runtime.block_on(future)
}

/// Waits for the browser to come back after a sign-in, without blocking the caller's thread.
pub async fn wait_for_browser(catcher: Catcher) -> Option<Callback> {
    let (said, heard) = tokio::sync::oneshot::channel();
    std::thread::Builder::new()
        .name("blank-sign-in".to_string())
        .spawn(move || {
            said.send(catcher.wait()).ok();
        })
        .ok()?;
    heard.await.ok().flatten()
}
