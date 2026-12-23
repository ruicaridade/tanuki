# WordprocessingML

Use a namespace-aware XML editor on the affected DOCX parts. Preserve unrelated package entries, relationships and namespace declarations. Allocate fresh IDs alongside existing revisions and comments.

Use `w:del` with `w:delText` for removed text and `w:ins` with `w:t` for added text. Retain run properties and preserve significant spaces. Give each revision an author and timestamp.

Pair `w:commentRangeStart` and `w:commentRangeEnd` with a `w:commentReference` run and a matching entry in the comments part. When introducing that part, register its content type and relationship from the document.
