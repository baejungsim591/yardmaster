#!/usr/bin/env node
'use strict';
// The binary lives in the platform package that "yardmaster" depends on; resolve it
// from there, so it works whether or not npm hoisted that package.
require('yardmaster/lib/launch.js').run('yardmaster-mcp');
