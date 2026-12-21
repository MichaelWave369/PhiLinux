import {createRoot} from 'react-dom/client';
import {backendStatus} from './foundation.ts';
import './style.css';
function App(){return <main><header><p>PHI369 LABS · LOCAL WORKSPACE</p><h1>ΦLinux <small>KernelBridge</small></h1></header>
<section aria-labelledby="terminal"><h2 id="terminal">Terminal foundation</h2><p role="status">{backendStatus()}</p>
<form><label>Command <input disabled placeholder="Runtime not connected"/></label><button disabled>Preview</button></form>
<p>R00 provides the frontend shell only. No command, host process, guest kernel, network service, or simulated result is started here.</p></section></main>}
createRoot(document.getElementById('root')!).render(<App/>);
