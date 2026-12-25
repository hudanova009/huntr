# 07 — File Upload, Download & Path Traversal (OWASP WSTG-BUSL / INPV)
Objective: Test file upload restrictions, download handlers, and directory traversal.
Checklist:
1. Unrestricted File Upload: test uploading `.php`, `.phtml`, `.svg` (with XSS script), `.html`, double extensions (`shell.php.jpg`), null byte, and spoofed `Content-Type: image/jpeg`.
2. Verify whether uploaded files are stored inside webroot and executable/rendered inline (`Content-Disposition` missing).
3. Path Traversal / LFI: test `../../etc/passwd`, `..\windows\win.ini`, URL-encoded `%2e%2e%2f` on file download, attachment preview, or template parameters (`file=`, `path=`, `doc=`).
4. Attachment IDOR: verify whether private uploaded attachments can be downloaded directly via URL without authorization.
