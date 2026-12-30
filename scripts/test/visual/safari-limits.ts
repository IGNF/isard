/**
 * The WebGPU limits Safari 26 knows, the oldest browser isard supports (docs/guide/devices.md), and the refusal it
 * makes of any other. The tests' Chrome is recent and knows more: an engine that asks for a newer limit gets its device
 * there and none in Safari, no map at all (wgpu 31 did). The names are MDN's (`GPUSupportedLimits`, browser-compat-data).
 */
const SAFARI_26_LIMITS = [
  'maxBindGroups',
  'maxBindGroupsPlusVertexBuffers',
  'maxBindingsPerBindGroup',
  'maxBufferSize',
  'maxColorAttachmentBytesPerSample',
  'maxColorAttachments',
  'maxComputeInvocationsPerWorkgroup',
  'maxComputeWorkgroupSizeX',
  'maxComputeWorkgroupSizeY',
  'maxComputeWorkgroupSizeZ',
  'maxComputeWorkgroupsPerDimension',
  'maxComputeWorkgroupStorageSize',
  'maxDynamicStorageBuffersPerPipelineLayout',
  'maxDynamicUniformBuffersPerPipelineLayout',
  'maxInterStageShaderVariables',
  'maxSampledTexturesPerShaderStage',
  'maxSamplersPerShaderStage',
  'maxStorageBufferBindingSize',
  'maxStorageBuffersPerShaderStage',
  'maxStorageTexturesPerShaderStage',
  'maxTextureArrayLayers',
  'maxTextureDimension1D',
  'maxTextureDimension2D',
  'maxTextureDimension3D',
  'maxUniformBufferBindingSize',
  'maxUniformBuffersPerShaderStage',
  'maxVertexAttributes',
  'maxVertexBufferArrayStride',
  'maxVertexBuffers',
  'minStorageBufferOffsetAlignment',
  'minUniformBufferOffsetAlignment',
];

/** The script a page runs first: `requestDevice` refuses, as Safari 26, a limit it does not know */
export const refuseNewerLimits = `{
  const known = new Set(${JSON.stringify(SAFARI_26_LIMITS)});
  const adapter = globalThis.GPUAdapter?.prototype;
  const requestDevice = adapter?.requestDevice;

  if (requestDevice) {
    adapter.requestDevice = function (descriptor) {
      const unknown = Object.entries(descriptor?.requiredLimits ?? {}).filter(([name, value]) => value !== undefined && !known.has(name));

      return unknown.length > 0
        ? Promise.reject(new DOMException('limits Safari 26 does not know: ' + unknown.map(([name]) => name).join(', '), 'OperationError'))
        : requestDevice.call(this, descriptor);
    };
  }
}`;
