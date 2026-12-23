use matrix_sdk_ui::Timeline;

use super::PAGE_SIZE;

pub(crate) struct Paginated {
    pub(crate) reached_start: bool,
    pub(crate) pages: u16,
    pub(crate) stalled_on_cache: bool,
    /// After an error, "nothing older" is not known.
    pub(crate) failed: bool,
}

/// Counts items: `paginate_backwards` can move only the skip window, and reactions and edits add
/// none. `page_budget` caps a burst of `/messages` calls.
pub(crate) async fn paginate_to(
    timeline: &Timeline,
    target_total: usize,
    page_budget: u16,
) -> Paginated {
    let mut last_len = timeline.items().await.len();
    let mut pages = 0u16;
    let mut stalled_on_cache = false;
    let mut failed = false;
    while last_len < target_total {
        if pages >= page_budget {
            tracing::debug!(
                pages,
                items = last_len,
                target_total,
                "back-pagination hit page budget; rest loads on scroll"
            );
            break;
        }
        pages += 1;
        match timeline.paginate_backwards(PAGE_SIZE).await {
            Ok(true) => {
                return Paginated {
                    reached_start: true,
                    pages,
                    stalled_on_cache: false,
                    failed: false,
                }
            }
            Ok(false) => {
                let len = timeline.items().await.len();
                if len == last_len {
                    break;
                }
                last_len = len;
            }
            Err(error) => {
                stalled_on_cache = crate::matrix::cache_repair::is_stale_cache(&error);
                failed = true;
                tracing::debug!(%error, stalled_on_cache, "back-pagination failed");
                break;
            }
        }
    }
    Paginated {
        reached_start: false,
        pages,
        stalled_on_cache,
        failed,
    }
}
