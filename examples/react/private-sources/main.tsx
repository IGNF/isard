/**
 * Private sources in React: a private stream of the Géoplateforme read with an account. Once signed in, its
 * `Authorization` header goes with every request isard makes to the private streams (`setRequestHeaders`), and the
 * communes of the Métropole Nice Côte d'Azur come as vector tiles (`<VectorTiles>`, `<Raster>`), colored by their
 * forest; signed out, the header stops and the communes go.
 */
import { setRequestHeaders } from 'isard';
import { IsardMap, Raster, VectorTiles } from 'isard/react';
import { type FormEvent, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { element } from '../../shared/page.ts';
import { basic, CENTER, COMMUNES_STYLE, PRIVATE, refused } from '../../shared/private-sources.ts';

const App = () => {
  const [login, setLogin] = useState('');
  const [password, setPassword] = useState('');
  const [signedIn, setSignedIn] = useState(false);
  const [status, setStatus] = useState('');

  const signIn = async () => {
    const authorization = basic(login, password);

    setStatus('Signing in…');

    const why = await refused(authorization);

    if (why) {
      setStatus(why);

      return;
    }
    // Before the communes' tiles are asked for: the header on their first request
    setRequestHeaders(PRIVATE, { Authorization: authorization });
    setSignedIn(true);
    setStatus('Signed in: the communes, colored by their forest.');
  };

  const submit = (event: FormEvent) => {
    event.preventDefault();
    if (!signedIn) {
      signIn().catch((error: unknown) => setStatus(String(error)));

      return;
    }
    setRequestHeaders(PRIVATE);
    setSignedIn(false);
    setStatus('');
  };

  return (
    <>
      <IsardMap id="map" center={CENTER} zoom={9.5} basemap="ign-plan-grey">
        {signedIn && (
          <VectorTiles style={COMMUNES_STYLE} attribution="Métropole Nice Côte d’Azur, IGN (beta)">
            <Raster />
          </VectorTiles>
        )}
      </IsardMap>
      <div className="panel">
        <h1>Private sources</h1>
        <p>
          Sign in with a Géoplateforme account: its header goes with every request to the private streams, and the
          communes of the Métropole Nice Côte d’Azur come, colored by their forest.
        </p>
        <form className="account" onSubmit={submit}>
          <input
            type="text"
            value={login}
            placeholder="Login"
            autoComplete="username"
            required
            onChange={(event) => setLogin(event.target.value)}
          />
          <input
            type="password"
            value={password}
            placeholder="Password"
            autoComplete="current-password"
            required
            onChange={(event) => setPassword(event.target.value)}
          />
          <button type="submit">{signedIn ? 'Sign out' : 'Sign in'}</button>
        </form>
        <p className="note">{status}</p>
        <p className="note">
          The account is sent to the Géoplateforme only. The communes are a beta of the IGN, for the accounts given
          access.
        </p>
      </div>
    </>
  );
};

createRoot(element('root')).render(<App />);
