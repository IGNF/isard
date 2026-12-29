/** What iTowns' point cloud draws and still loads, read from its nodes: the layer itself counts the points of the nodes
 * it chose, whether they are loaded or not */

/** A node of iTowns' point cloud, the part read here */
export interface PointNode {
  /** Its points: -1 until its page of the file's hierarchy is read */
  numPoints: number;
  /** Its points on the GPU, once loaded */
  obj?: unknown;
}

/** The points drawn: those of the nodes chosen for the view that are loaded */
export const pointsDrawn = (chosen: Iterable<PointNode>): number =>
  [...chosen].reduce((sum, { numPoints, obj }) => sum + (obj ? Math.max(0, numPoints) : 0), 0);

/** Whether every node chosen for the view is loaded; a node without points has nothing to load */
export const pointsComplete = (chosen: Iterable<PointNode>): boolean =>
  [...chosen].every(({ numPoints, obj }) => obj !== undefined || numPoints === 0);
