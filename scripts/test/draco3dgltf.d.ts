/** The part of `draco3dgltf` that `gltf-fixture.ts` uses: the two Draco modules glTF Transform asks for */
declare module 'draco3dgltf' {
  const draco3d: {
    createDecoderModule: () => Promise<object>;
    createEncoderModule: () => Promise<object>;
  };

  export default draco3d;
}
