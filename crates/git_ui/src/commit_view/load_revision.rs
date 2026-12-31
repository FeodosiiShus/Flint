use super::*;

pub(super) fn decode_revision_text(content: Vec<u8>) -> Option<String> {
    if git::repository::is_binary_content(&content) {
        return None;
    }
    file_content::decode_text(content)
        .ok()
        .map(|decoded| decoded.text)
}

pub(super) fn load_revision_diff(
    repository: &mut Repository,
    base: String,
    head: Oid,
    path: RepoPath,
    cx: &mut Context<Repository>,
) -> Task<Result<CommitDiff>> {
    let contents = repository.load_revision_contents(
        vec![
            format!("{base}:{}", path.as_unix_str()),
            format!("{head}:{}", path.as_unix_str()),
        ],
        cx,
    );
    cx.background_spawn(async move {
        let mut contents = contents.await?.into_iter();
        let old_content = contents.next().flatten();
        let new_content = contents.next().flatten();
        let texts = [old_content, new_content].map(|content| content.map(decode_revision_text));
        let is_binary = texts.iter().flatten().any(Option::is_none);
        let [old_text, new_text] =
            texts.map(|text| text.map(|text| text.filter(|_| !is_binary).unwrap_or_default()));
        Ok(CommitDiff {
            files: vec![CommitFile {
                path,
                old_text,
                new_text,
                is_binary,
                is_truncated: false,
            }],
            is_shallow_boundary: false,
        })
    })
}
