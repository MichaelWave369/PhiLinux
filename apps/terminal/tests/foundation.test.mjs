import {test} from 'node:test';
import assert from 'node:assert/strict';
import {backendStatus} from '../src/foundation.ts';
test('foundation never reports execution availability',()=>assert.match(backendStatus(),/no runtime connected/));
