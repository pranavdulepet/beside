-- Publish the repository's Markdown guides on Pages with working local links.
local source = PANDOC_STATE.input_files[1]
local from_docs = source:match("^docs/") ~= nil
local github = "https://github.com/pranavdulepet/beside/"

function Link(link)
  local path, suffix = link.target:match("^([^#?]*)(.*)$")
  if path == "" or path:match("^%a[%w+.-]*:") or path:match("^/") then return end
  if from_docs and not path:match("^%.%./") then path = "docs/" .. path end
  path = path:gsub("^%.%./", "")
  local guide = path:match("^docs/([%w-]+)%.md$")
  if guide then
    link.target = guide .. ".html" .. suffix
  elseif path == "SECURITY.md" then
    link.target = "security.html" .. suffix
  elseif path:match("^website/") then
    link.target = path:gsub("^website/", "../") .. suffix
  else
    local view = path:match("/$") and "tree/main/" or "blob/main/"
    link.target = github .. view .. path .. suffix
  end
  return link
end
