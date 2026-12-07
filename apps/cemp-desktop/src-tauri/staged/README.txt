CEMP Desktop Staged Runtime Resources
====================================
During release packaging (`node scripts/stage-runtime.mjs`), the compiled `cemp-mcp` binary
and CEMP-owned worker assets (`workers/python-runtime`, `workers/rfem-python`, and any built
.NET workers) are staged into this directory and bundled into the installer.

Windows x64 also stages Blender Lab MCP in `workers/blender-mcp` with embedded Python,
the add-on archive, and the upstream source and license.
