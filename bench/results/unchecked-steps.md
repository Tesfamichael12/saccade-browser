| Failure | With expected result | Without |
|---|---|---|
| button does not exist | stopped at step 2: target_not_found | stopped at step 2: target_not_found |
| button is disabled | stopped at step 2: disabled | stopped at step 2: disabled |
| button is hidden | stopped at step 2: not_visible | stopped at step 2: not_visible |
| button is covered by a banner | stopped at step 2: covered_by | stopped at step 2: covered_by |
| two buttons share a name | stopped at step 2: ambiguous_target | stopped at step 2: ambiguous_target |
| identifier comes from an old document | stopped at step 2: stale_ref | stopped at step 2: stale_ref |
| required field is empty | stopped at step 1: unexpected_result | noticed later, at step 2: target_not_found |
| result text is wrong | stopped at step 1: unexpected_result | **not noticed** |
| dialog appears too late | stopped at step 1: unexpected_result | **not noticed** |
| unexpected dialog appears | stopped at step 1: unexpected_result | **not noticed** |
| server returns an error page | stopped at step 1: http_error | stopped at step 1: http_error |
| redirect to a sign-in page | stopped at step 1: authentication_required | **not noticed** |
| redirect to a site that is not allowed | stopped at step 1: site_not_allowed | stopped at step 1: site_not_allowed |
| tab closes during a step | stopped at step 2: page_closed | **not noticed** |
| browser crashes | stopped at step 1: browser_crashed | not comparable: the run ended before the crash |
| frame disappears | stopped at step 2: frame_detached | stopped at step 2: frame_detached |
| page never settles | stopped at step 1: not_settled | stopped at step 1: not_settled |
| element is replaced just before the click | stopped at step 1: stale_ref | stopped at step 1: stale_ref |
| field rejects the typed value | stopped at step 1: value_rejected | stopped at step 1: value_rejected |
| action needs confirmation | stopped at step 1: confirmation_required | stopped at step 1: confirmation_required |
stopped in time 13, noticed later 1, not noticed 5, not comparable 1
