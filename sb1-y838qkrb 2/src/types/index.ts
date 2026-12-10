// App-wide types that are not engine types (those live in src/engine/types.ts).

export interface LocationData {
  latitude: number;
  longitude: number;
  accuracy: number;
  timestamp: number;
}
